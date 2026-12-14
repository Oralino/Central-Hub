// Sample files and answers for the data artifacts (T-068) in the browser dev build (sample
// data only). Used by devMock.ts; never part of the app.
import type { Cell, QueryResult, SqliteSchema, Workbook } from "./api";

const pause = <T>(v: T, ms = 90) => new Promise<T>((r) => setTimeout(() => r(v), ms));

const OPENAPI = {
  openapi: "3.1.0",
  info: { title: "Invoice API", version: "1.4.0" },
  paths: {
    "/oauth/token": {
      post: {
        summary: "Exchange or refresh a token",
        requestBody: { content: { "application/json": { schema: { $ref: "#/components/schemas/TokenRequest" } } } },
        responses: {
          "200": {
            description: "A new token pair",
            content: { "application/json": { schema: { $ref: "#/components/schemas/TokenPair" } } },
          },
          "401": { description: "The refresh token expired", content: {} },
          "429": { content: {} },
        },
        "x-rate-limit": 60,
        deprecated: false,
      },
    },
    "/invoices": {
      get: { summary: "List invoices", responses: { "200": { description: "Invoices" } } },
      post: { summary: "Create an invoice", responses: { "201": { description: "Created" } } },
    },
    "/invoices/{id}": {
      get: { summary: "One invoice", responses: { "200": { description: "The invoice" } } },
      patch: { summary: "Update", responses: { "200": { description: "Updated" } } },
      delete: { summary: "Delete", responses: { "204": { description: "Deleted" } } },
    },
  },
  components: {
    schemas: {
      TokenRequest: { type: "object", required: ["grant_type"], properties: { grant_type: { type: "string" } } },
      TokenPair: {
        type: "object",
        properties: {
          access_token: { type: "string" },
          refresh_token: { type: "string" },
          expires_in: { type: "integer" },
        },
      },
    },
  },
};

const COMPOSE = `# Local services for the invoice API.
services:
  api:
    build: .
    ports:
      - "8080:8080"
    environment:
      DATABASE_URL: sqlite:///data/invoices.db
      TOKEN_TTL_MINUTES: 15
    depends_on: [cache]
  cache:
    image: redis:7
    restart: unless-stopped
volumes:
  data: {}
`;

const FLOW = `flowchart TD
  A[Client request] --> B{Token valid?}
  B -- yes --> C[Call API]
  B -- no --> D[Refresh lock]
  D --> E{Refresh in flight?}
  E -- yes --> F[Wait for result]
  E -- no --> G[POST /oauth/token]
  G --> H[Store new pair]
  F --> C
  H --> C
  G -. 5xx .-> R[Retry with backoff]
  R -.-> G
`;

const CSV = `Invoice,Client,Issued,Due,Amount,Status
INV-1042,Acme Corp,2026-10-02,2026-11-01,4200.00,Paid
INV-1043,Globex,2026-10-11,2026-12-01,1180.50,Overdue
INV-1044,Initech,2026-10-18,2026-12-18,860.00,Draft
INV-1045,Umbrella,2026-11-02,2026-12-02,12400.00,Paid
INV-1046,Hooli,2026-11-09,2026-12-09,3075.25,Sent
INV-1047,"Stark, Ind.",2026-11-14,2026-12-14,7950.00,Sent
`;

export const DATA_FILES: Record<string, string> = {
  "docs/openapi.json": JSON.stringify(OPENAPI, null, 2) + "\n",
  "docker-compose.yml": COMPOSE,
  "docs/token-refresh.mmd": FLOW,
  "data/invoices.csv": CSV,
};

/** Binary sample files: listed in the tree, read through their own commands. */
export const DATA_BINARY = ["data/invoices.db", "data/q4-invoices.xlsx"];

const SCHEMA: SqliteSchema = {
  sqliteVersion: "3.50.4",
  size: 4_400_000,
  tables: [
    {
      name: "clients",
      kind: "table",
      rows: 86,
      columns: [
        { name: "id", declType: "INTEGER", pk: true, notNull: false, references: null },
        { name: "name", declType: "TEXT", pk: false, notNull: true, references: null },
      ],
    },
    {
      name: "invoices",
      kind: "table",
      rows: 1284,
      columns: [
        { name: "id", declType: "INTEGER", pk: true, notNull: false, references: null },
        { name: "client_id", declType: "INTEGER", pk: false, notNull: false, references: "clients.id" },
        { name: "total", declType: "REAL", pk: false, notNull: false, references: null },
        { name: "status", declType: "TEXT", pk: false, notNull: false, references: null },
        { name: "due", declType: "TEXT", pk: false, notNull: false, references: null },
      ],
    },
    {
      name: "payments",
      kind: "table",
      rows: 2031,
      columns: [
        { name: "id", declType: "INTEGER", pk: true, notNull: false, references: null },
        { name: "invoice_id", declType: "INTEGER", pk: false, notNull: false, references: "invoices.id" },
        { name: "amount", declType: "REAL", pk: false, notNull: false, references: null },
      ],
    },
    {
      name: "open_invoices",
      kind: "view",
      rows: null,
      columns: [{ name: "id", declType: "INTEGER", pk: false, notNull: false, references: null }],
    },
  ],
};

export const sqliteSchema = () => pause(SCHEMA);

export const sqliteQuery = (_root: string, _path: string, sql: string): Promise<QueryResult> => {
  if (/\b(insert|update|delete|drop|create|alter)\b/i.test(sql))
    return Promise.reject("This view is read-only: only queries that read data can run.");
  if (/group by/i.test(sql))
    return pause({
      columns: ["name", "open", "owed", "next_due"],
      rows: [
        ["Globex", 3, 4961.5, "2026-12-01"],
        ["Hooli", 2, 3075.25, "2026-12-09"],
        ["Initech", 1, 860, "2026-12-18"],
        ["Soylent", 1, 640, "2026-12-25"],
      ],
      truncated: false,
      ms: 3,
    });
  const table = /from\s+"?(\w+)"?/i.exec(sql)?.[1] ?? "invoices";
  const t = SCHEMA.tables.find((x) => x.name === table);
  if (!t) return Promise.reject(`no such table: ${table}`);
  const rows: Cell[][] = Array.from({ length: 12 }, (_, i) =>
    t.columns.map((c, j) =>
      c.declType === "INTEGER"
        ? i + 1 + j
        : c.declType === "REAL"
          ? Math.round((i + 1) * 431.75 * 100) / 100
          : `${c.name} ${i + 1}`,
    ),
  );
  return pause({ columns: t.columns.map((c) => c.name), rows, truncated: false, ms: 1 });
};

const XLSX_ROWS: Cell[][] = [
  ["Invoice", "Client", "Issued", "Due", "Amount", "Status", "Days late"],
  ["INV-1042", "Acme Corp", "2026-10-02", "2026-11-01", 4200, "Paid", 0],
  ["INV-1043", "Globex", "2026-10-11", "2026-12-01", 1180.5, "Overdue", 11],
  ["INV-1044", "Initech", "2026-10-18", "2026-12-18", 860, "Draft", 0],
  ["INV-1045", "Umbrella", "2026-11-02", "2026-12-02", 12400, "Paid", 0],
  ["INV-1046", "Hooli", "2026-11-09", "2026-12-09", 3075.25, "Sent", 3],
  ["INV-1047", "Stark Ind.", "2026-11-14", "2026-12-14", 7950, "Sent", 0],
  ["INV-1048", "Wayne Ent.", "2026-11-20", "2026-12-20", 2310.4, "Draft", 0],
  ["INV-1049", "Soylent", "2026-11-25", "2026-12-25", 640, "Sent", 0],
  ["INV-1050", "Tyrell", "2026-12-01", "2026-12-31", 5500, "Sent", 0],
  ["Total", null, null, null, 38116.15, null, null],
];

export const readWorkbook = (): Promise<Workbook> =>
  pause({
    size: 18_400,
    sheets: [
      {
        name: "Invoices",
        rows: XLSX_ROWS,
        formulas: [
          ...XLSX_ROWS.slice(1, 10).map((_, i): [number, number, string] => [i + 1, 6, `=MAX(0, TODAY() - D${i + 2})`]),
          [10, 4, "=SUM(E2:E10)"],
        ],
        truncated: false,
      },
      {
        name: "Summary",
        rows: [
          ["Status", "Count", "Amount"],
          ["Paid", 2, 16600],
          ["Sent", 4, 17165.25],
          ["Draft", 2, 3170.4],
          ["Overdue", 1, 1180.5],
        ],
        formulas: [],
        truncated: false,
      },
    ],
  });
