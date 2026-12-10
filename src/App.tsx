import { useEffect, useState } from "react";
import Sidebar, { type View } from "./components/Sidebar";
import ChatView from "./components/ChatView";
import ContextPanel from "./components/ContextPanel";
import ExtensionsView from "./extensions/ExtensionsView";
import type { ChatSummary } from "./chats/api";
import { onNewChat } from "./chats/liveRuns";

// App shell from DESIGN.md "Layout": sidebar 240px | main | context panel 260px.
// The context panel hides below 1200px window width and on the Extensions view.
export default function App() {
  const [view, setView] = useState<View>("chat");
  // The imported chat open in the chat view (T-009); null is a new hub chat.
  const [chat, setChat] = useState<ChatSummary | null>(null);
  // A new chat (T-011) starts in the folder of the chat the owner was last in.
  const [lastFolder, setLastFolder] = useState<string | null>(null);
  useEffect(() => {
    if (chat?.folder) setLastFolder(chat.folder);
  }, [chat]);
  // When a chat the hub started reports its id, open it.
  useEffect(() => onNewChat(setChat), []);
  const cols =
    view === "chat"
      ? "grid-cols-[240px_minmax(0,1fr)] min-[1200px]:grid-cols-[240px_minmax(0,1fr)_260px]"
      : "grid-cols-[240px_minmax(0,1fr)]";
  return (
    <div className={`grid h-full grid-rows-1 ${cols}`}>
      <Sidebar view={view} onView={setView} selected={chat} onSelect={setChat} />
      {view === "chat" ? (
        <>
          <ChatView chat={chat} defaultFolder={lastFolder} />
          <ContextPanel />
        </>
      ) : (
        <ExtensionsView />
      )}
    </div>
  );
}
