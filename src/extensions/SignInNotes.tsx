// Sign-ins left to do after adding from Discover (T-212), where no chat card can show them. Rendered
// by ExtensionsView above the list until each is done or dismissed.
import { useState } from "react";
import { getPhoneTransport } from "../phone/transport";
import { Button, Callout } from "../ui";
import type { AddedServer } from "./api";
import { errorText } from "./api";
import { api } from "./client";
import { TOOL_LABEL } from "./list";
import { menuName, noServerText } from "./suggest";

export default function SignInNotes({
  servers,
  onDone,
}: {
  servers: readonly AddedServer[];
  onDone: (server: AddedServer) => void;
}) {
  return servers.map((s) => <Note key={`${s.tool}:${s.changeId}`} server={s} onDone={() => onDone(s)} />);
}

function Note({ server, onDone }: { server: AddedServer; onDone: () => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  /** Can also turn out when signing in, after a skipped check. */
  const [noServer, setNoServer] = useState(server.signIn === "noServer");
  const inTool = server.signIn === "inTool";
  const phone = getPhoneTransport() !== null;
  if (noServer)
    return (
      <Callout tone="warning">
        <p>{noServerText(server.title, server.tool)}</p>
        <Button variant="ghost" size="sm" className="mt-2" onClick={onDone}>
          Got it
        </Button>
      </Callout>
    );
  function signIn() {
    setBusy(true);
    setError(null);
    api
      .signInExtension(server.tool, server.name)
      .then((result) => (result === "noServer" ? setNoServer(true) : onDone()))
      .catch((e) => {
        setError(errorText(e));
        setBusy(false);
      });
  }
  return (
    <Callout tone="warning">
      <p>
        {server.title} needs you to sign in for {TOOL_LABEL[server.tool]}.
        {inTool &&
          ` Central can't start this sign-in. Run agy in a terminal, type /mcp, pick ${menuName(server.name)} and choose Authenticate.`}
        {phone && !inTool && " Finish signing in on your PC."}
      </p>
      {error && (
        <p role="alert" className="mt-1 wrap-anywhere">
          {error}
        </p>
      )}
      <div className="mt-2 flex flex-wrap gap-1.5">
        {!inTool && !phone && (
          <Button size="sm" busy={busy} onClick={signIn}>
            {busy ? "Waiting for sign-in" : "Sign in"}
          </Button>
        )}
        {busy ? (
          <Button variant="ghost" size="sm" onClick={() => void api.cancelSignIn().catch(() => {})}>
            Cancel
          </Button>
        ) : (
          <Button variant="ghost" size="sm" onClick={onDone}>
            {inTool ? "Got it" : "Not now"}
          </Button>
        )}
      </div>
    </Callout>
  );
}
