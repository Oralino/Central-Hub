// Validates src-tauri/src/routing/catalog.json shape and probes every provider endpoint
// without sending any API key or personal details.
// Run with: node scripts/check-api-catalog.mjs [path/to/catalog.json]
import { readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const DEFAULT_CATALOG = join(ROOT, "src-tauri/src/routing/catalog.json");
const CONCURRENCY = 12;
const TIMEOUT_MS = 8000;
const USER_AGENT = "HTTPClient/1.0";
const DUMMY_FIELD_VALUE = "00000000000000000000000000000000";
const REQUIRED_KEYS = ["id", "name", "baseUrl", "keyUrl", "docsUrl", "keyless", "freeTier", "modelsPath", "fields"];

// Checks the JSON schema, unique ids, https URLs, field placeholders and forbidden characters.
function validateCatalog(rawText, entries) {
  const errors = [];
  if (rawText.includes("\u00b7")) {
    errors.push("catalog contains a middle dot character");
  }
  if (!Array.isArray(entries)) {
    return ["catalog root must be a JSON array"];
  }

  const seenIds = new Set();
  for (let i = 0; i < entries.length; i++) {
    const entry = entries[i];
    const tag = `entry[${i}]`;
    if (!entry || typeof entry !== "object" || Array.isArray(entry)) {
      errors.push(`${tag}: must be an object`);
      continue;
    }

    const keys = Object.keys(entry);
    for (const key of REQUIRED_KEYS) {
      if (!(key in entry)) errors.push(`${tag}: missing field "${key}"`);
    }
    for (const key of keys) {
      if (!REQUIRED_KEYS.includes(key)) errors.push(`${tag}: unexpected field "${key}"`);
    }

    const id = entry.id;
    const label = typeof id === "string" && id ? id : tag;
    if (typeof id !== "string" || !/^[a-z0-9]+(?:-[a-z0-9]+)*$/.test(id)) {
      errors.push(`${label}: id must be lowercase a-z, 0-9, and hyphens`);
    } else if (seenIds.has(id)) {
      errors.push(`${label}: duplicate id`);
    } else {
      seenIds.add(id);
    }

    if (typeof entry.name !== "string" || entry.name.trim().length === 0) {
      errors.push(`${label}: name must be a non-empty string`);
    }

    if (typeof entry.keyless !== "boolean") {
      errors.push(`${label}: keyless must be a boolean`);
    }
    if (typeof entry.freeTier !== "boolean") {
      errors.push(`${label}: freeTier must be a boolean`);
    }

    if (entry.modelsPath !== null && (typeof entry.modelsPath !== "string" || !entry.modelsPath.startsWith("/"))) {
      errors.push(`${label}: modelsPath must be null or a string starting with "/"`);
    }

    if (!Array.isArray(entry.fields)) {
      errors.push(`${label}: fields must be an array`);
    } else {
      const seenFields = new Set();
      for (const field of entry.fields) {
        if (typeof field !== "string" || !/^[a-zA-Z0-9_-]+$/.test(field)) {
          errors.push(`${label}: invalid field name "${String(field)}"`);
        } else if (seenFields.has(field)) {
          errors.push(`${label}: duplicate field "${field}"`);
        } else {
          seenFields.add(field);
        }
      }
    }

    if (typeof entry.baseUrl !== "string" || !entry.baseUrl.startsWith("https://")) {
      errors.push(`${label}: baseUrl must start with https://`);
    } else {
      if (entry.baseUrl.endsWith("/")) {
        errors.push(`${label}: baseUrl must not have a trailing slash`);
      }
      const placeholders = [...entry.baseUrl.matchAll(/\{([^}]+)\}/g)].map((m) => m[1]);
      const fieldSet = new Set(Array.isArray(entry.fields) ? entry.fields : []);
      for (const placeholder of placeholders) {
        if (!fieldSet.has(placeholder)) {
          errors.push(`${label}: baseUrl placeholder "{${placeholder}}" is not listed in fields`);
        }
      }
      for (const field of fieldSet) {
        if (!entry.baseUrl.includes(`{${field}}`)) {
          errors.push(`${label}: field "${field}" does not appear in baseUrl`);
        }
      }
      const resolvedBase = entry.baseUrl.replace(/\{[^}]+\}/g, DUMMY_FIELD_VALUE);
      try {
        new URL(resolvedBase);
      } catch {
        errors.push(`${label}: baseUrl is not a valid URL`);
      }
    }

    for (const urlField of ["keyUrl", "docsUrl"]) {
      const value = entry[urlField];
      if (typeof value !== "string" || !value.startsWith("https://")) {
        errors.push(`${label}: ${urlField} must start with https://`);
      } else {
        try {
          new URL(value);
        } catch {
          errors.push(`${label}: ${urlField} is not a valid URL`);
        }
      }
    }
  }

  return errors;
}

// Detects HTML responses even when a server returns HTTP 200 or an error code with a web page.
function isHtmlResponse(contentType, bodyText) {
  if (/text\/html|application\/xhtml\+xml/i.test(contentType)) return true;
  const trimmed = bodyText.trimStart().slice(0, 120).toLowerCase();
  return trimmed.startsWith("<!doctype html") || trimmed.startsWith("<html");
}

// Returns true when the body parses as JSON (regardless of minor content-type quirks).
function isJsonBody(bodyText) {
  const trimmed = bodyText.trim();
  if (!trimmed) return false;
  try {
    JSON.parse(trimmed);
    return true;
  } catch {
    return false;
  }
}

// Classifies fetch/network errors into concise, readable labels.
function describeNetworkError(err) {
  if (err?.name === "TimeoutError" || err?.name === "AbortError") {
    return "timeout";
  }
  const code = err?.cause?.code || err?.code || "";
  if (code === "ENOTFOUND" || code === "EAI_AGAIN") return `DNS failure (${code})`;
  if (code === "ECONNREFUSED") return "connection refused";
  if (code === "ECONNRESET") return "connection reset";
  if (code === "ETIMEDOUT") return "timeout";
  if (typeof code === "string" && code.startsWith("ERR_TLS")) return `TLS error (${code})`;
  if (typeof code === "string" && code.startsWith("UNABLE_TO_VERIFY")) return `TLS error (${code})`;
  const msg = err?.cause?.message || err?.message || String(err);
  return code ? `${code}: ${msg}` : msg;
}

// Probes one catalog entry without credentials and classifies it as ok or problem.
async function probeEntry(entry) {
  const resolvedBase = entry.baseUrl.replace(/\{[^}]+\}/g, DUMMY_FIELD_VALUE);
  const useModels = entry.modelsPath !== null;
  const method = useModels ? "GET" : "POST";
  const url = useModels ? `${resolvedBase}${entry.modelsPath}` : `${resolvedBase}/chat/completions`;
  const headers = {
    "User-Agent": USER_AGENT,
    Accept: "application/json",
  };
  const init = {
    method,
    headers,
    redirect: "manual",
    signal: AbortSignal.timeout(TIMEOUT_MS),
  };
  if (!useModels) {
    headers["Content-Type"] = "application/json";
    init.body = "{}";
  }

  try {
    const res = await fetch(url, init);
    const status = res.status;
    if (status >= 300 && status < 400) {
      const loc = res.headers.get("location") || "";
      return {
        id: entry.id,
        ok: false,
        detail: `HTTP ${status} redirect${loc ? ` -> ${loc}` : ""} (${method} ${url})`,
      };
    }

    const contentType = res.headers.get("content-type") || "";
    const text = await res.text();
    const html = isHtmlResponse(contentType, text);
    const json = !html && isJsonBody(text);

    if (html) {
      return {
        id: entry.id,
        ok: false,
        detail: `HTML page (HTTP ${status}, ${method} ${url})`,
      };
    }

    if (status === 200 && json) {
      return {
        id: entry.id,
        ok: true,
        detail: `HTTP 200 JSON (${method} ${url})`,
      };
    }

    if ((status === 400 || status === 401 || status === 403) && json) {
      return {
        id: entry.id,
        ok: true,
        detail: `HTTP ${status} JSON (${method} ${url})`,
      };
    }

    return {
      id: entry.id,
      ok: false,
      detail: `HTTP ${status}${json ? " JSON" : " non-JSON"} (${method} ${url})`,
    };
  } catch (err) {
    return {
      id: entry.id,
      ok: false,
      detail: `${describeNetworkError(err)} (${method} ${url})`,
    };
  }
}

// Runs async tasks with a fixed worker pool while preserving input order in results.
async function runPool(items, concurrency, worker) {
  const results = new Array(items.length);
  let nextIndex = 0;

  async function runWorker() {
    while (nextIndex < items.length) {
      const idx = nextIndex++;
      results[idx] = await worker(items[idx], idx);
    }
  }

  const workers = Array.from({ length: Math.min(concurrency, items.length) }, () => runWorker());
  await Promise.all(workers);
  return results;
}

async function main() {
  const catalogPath = process.argv[2] ? resolve(process.argv[2]) : DEFAULT_CATALOG;
  const rawText = readFileSync(catalogPath, "utf8");
  let entries;
  try {
    entries = JSON.parse(rawText);
  } catch (err) {
    console.error(`Failed to parse ${catalogPath}: ${err.message}`);
    process.exit(1);
  }

  const schemaErrors = validateCatalog(rawText, entries);
  if (schemaErrors.length > 0) {
    console.error(`Schema validation failed (${schemaErrors.length} errors):`);
    for (const err of schemaErrors) {
      console.error(`  - ${err}`);
    }
    process.exit(1);
  }

  const startedAt = Date.now();
  const results = await runPool(entries, CONCURRENCY, probeEntry);
  const elapsedSec = ((Date.now() - startedAt) / 1000).toFixed(1);

  let okCount = 0;
  let problemCount = 0;
  for (const result of results) {
    const statusLabel = result.ok ? "ok" : "problem";
    if (result.ok) okCount++;
    else problemCount++;
    console.log(`${statusLabel.padEnd(8)} ${result.id.padEnd(24)} ${result.detail}`);
  }

  const freeCount = entries.filter((e) => e.freeTier).length;
  const keylessCount = entries.filter((e) => e.keyless).length;
  console.log(
    `\nSummary: ${entries.length} total, ${freeCount} free tier, ${keylessCount} keyless | ${okCount} ok, ${problemCount} problem (${elapsedSec}s)`,
  );
}

await main();
