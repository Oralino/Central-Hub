import type { ChatRef } from "../chats/api";
import { ChatChangesSection } from "./ChatChangesSection";
import { ChatEnvironmentRow } from "./ChatEnvironmentRow";
import { ChatOutputsSection } from "./ChatOutputsSection";
import { ChatPlanSection } from "./ChatPlanSection";
import { ChatStepsSection } from "./ChatStepsSection";

/**
 * The open chat's read-only rows (T-083), below Context in the right-hand panel: where it runs,
 * its plan, the files it wrote, what changed in the folder, and the tool calls it made. Each is a
 * Disclosure row that remembers whether it was open.
 */
export function ChatPanelRows({ chat }: { chat: ChatRef }) {
  return (
    <>
      <ChatEnvironmentRow chat={chat} />
      <ChatPlanSection chat={chat} />
      <ChatOutputsSection chat={chat} />
      <ChatChangesSection chat={chat} />
      <ChatStepsSection chat={chat} />
    </>
  );
}
