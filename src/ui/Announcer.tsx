// Announcer: says a view's Answer to screen readers through one status line that stays in the page (T-161). A
// sentence with its own aria-live is lost when the view swaps the component around it, because a new element is
// not a change of an old one. Answers inside report their title here and are then not live themselves. Used by Jobs.
import {
  createContext,
  useContext,
  useEffect,
  useState,
  type Dispatch,
  type ReactNode,
  type SetStateAction,
} from "react";

const AnnounceContext = createContext<Dispatch<SetStateAction<string>> | null>(null);

export function Announcer({ children }: { children: ReactNode }) {
  const [text, setText] = useState("");
  return (
    <AnnounceContext.Provider value={setText}>
      <div role="status" className="sr-only">
        {text}
      </div>
      {children}
    </AnnounceContext.Provider>
  );
}

/** Reports `title` to the Announcer around it; false when there is none, so the caller stays live itself. */
export function useAnnounced(title: ReactNode): boolean {
  const announce = useContext(AnnounceContext);
  const text = typeof title === "string" ? title : null;
  useEffect(() => {
    if (!announce || text === null) return;
    announce(text);
    // Gone from the view: its words must not stay behind, unless another answer has replaced them.
    return () => announce((now) => (now === text ? "" : now));
  }, [announce, text]);
  return announce !== null && text !== null;
}
