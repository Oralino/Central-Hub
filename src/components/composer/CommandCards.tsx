// Result cards for composer commands (T-089), drawn in the chat feed.
import { useEffect, useRef } from "react";
import { Button, Callout, Spinner } from "../../ui";
import { dismissCard, useCards } from "./cards";

export function CommandCards({ chatKey }: { chatKey: string }) {
  const cards = useCards(chatKey);
  const last = useRef<HTMLDivElement>(null);
  // A new card scrolls into view, like a new message does.
  useEffect(() => {
    if (cards.length > 0) last.current?.scrollIntoView({ block: "nearest" });
  }, [cards.length]);
  if (cards.length === 0) return null;
  return (
    <>
      {cards.map((c) => (
        <Callout key={c.id} tone={c.tone} icon={c.running ? null : undefined}>
          <div className="flex items-start gap-2">
            {c.running && <Spinner />}
            <p className="min-w-0 flex-1">
              <span className="font-mono text-[12px] text-text">{c.command}</span>
              <span className="ml-2">{c.text}</span>
            </p>
            <Button
              variant="ghost"
              size="sm"
              iconOnly
              icon="x"
              aria-label={`Dismiss ${c.command} note`}
              onClick={() => dismissCard(chatKey, c.id)}
            />
          </div>
        </Callout>
      ))}
      <div ref={last} />
    </>
  );
}
