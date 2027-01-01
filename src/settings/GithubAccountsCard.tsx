// GitHub account per repository (T-091, Settings > General): the name pull requests are made with.
// Names only: the login and token stay with the GitHub CLI (`gh auth login`), never here.
import { useState } from "react";
import { Button, Field, Icon } from "../ui";
import { repoKey, validAccount } from "../review/display";

export function GithubAccountsCard({
  accounts,
  onChange,
}: {
  accounts: Record<string, string>;
  onChange: (next: Record<string, string>, message: string) => void;
}) {
  const [folder, setFolder] = useState("");
  const [name, setName] = useState("");
  const [error, setError] = useState<string | undefined>();
  const entries = Object.entries(accounts).sort(([a], [b]) => a.localeCompare(b));

  const add = () => {
    const key = repoKey(folder);
    const account = name.trim();
    if (!key) return setError("Enter the repository folder.");
    if (!validAccount(account)) return setError("Use letters, digits and hyphens only, up to 39 characters.");
    setError(undefined);
    onChange({ ...accounts, [key]: account }, `Pull requests in this folder use ${account}.`);
    setFolder("");
    setName("");
  };

  return (
    <div className="space-y-3 rounded-lg border border-line bg-surface-card p-3.5">
      <div>
        <div className="text-[13px] text-text">GitHub accounts</div>
        <div className="text-[11px] text-text-muted">
          The account each repository opens pull requests with. Only the name is saved; the login stays with the GitHub
          CLI (gh auth login).
        </div>
      </div>
      {entries.length > 0 && (
        <ul className="divide-y divide-line rounded-md border border-line">
          {entries.map(([key, account]) => (
            <li key={key} className="flex items-center gap-3 px-3 py-2">
              <Icon name="folder" size={14} className="shrink-0 text-text-tertiary" />
              <span className="min-w-0 flex-1 truncate font-mono text-[12px] text-text-secondary" title={key}>
                {key}
              </span>
              <span className="font-mono text-[12px] text-text">{account}</span>
              <Button
                size="sm"
                variant="ghost"
                icon="trash"
                iconOnly
                aria-label={`Remove the account for ${key}`}
                onClick={() => {
                  const next = { ...accounts };
                  delete next[key];
                  onChange(next, "GitHub account removed.");
                }}
              />
            </li>
          ))}
        </ul>
      )}
      <div className="grid grid-cols-[minmax(0,1fr)_200px_auto] items-start gap-2 max-sm:grid-cols-1">
        <Field
          label="Repository folder"
          mono
          value={folder}
          onChange={(e) => setFolder(e.target.value)}
          placeholder="C:\Projects\invoice-api"
        />
        <Field
          label="GitHub account"
          mono
          value={name}
          onChange={(e) => setName(e.target.value)}
          placeholder="octocat"
          autoComplete="off"
          error={error}
        />
        <Button
          size="sm"
          className="mt-[26px] max-sm:mt-1 max-sm:w-fit"
          onClick={add}
          disabled={!folder.trim() || !name.trim()}
        >
          Save account
        </Button>
      </div>
    </div>
  );
}
