// The folder of the chat being shown, so a reply can turn its file paths into cards (T-089).
import { createContext, useContext, type ReactNode, type Ref } from "react";

const ChatFolderContext = createContext<string | null>(null);

export const useChatFolder = () => useContext(ChatFolderContext);

/** The chat's message column: a div that also tells the replies inside it which folder they are in. */
export function FolderColumn({
  folder,
  className,
  ariaLive,
  columnRef,
  children,
}: {
  folder: string | null;
  className?: string;
  ariaLive?: "polite";
  columnRef?: Ref<HTMLDivElement>;
  children: ReactNode;
}) {
  return (
    <ChatFolderContext.Provider value={folder}>
      <div ref={columnRef} className={className} aria-live={ariaLive}>
        {children}
      </div>
    </ChatFolderContext.Provider>
  );
}
