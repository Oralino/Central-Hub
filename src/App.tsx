import Sidebar from "./components/Sidebar";
import ChatView from "./components/ChatView";
import ContextPanel from "./components/ContextPanel";

// App shell from DESIGN.md "Layout": sidebar 240px | main | context panel 260px.
// The context panel hides below 1200px window width.
export default function App() {
  return (
    <div className="grid h-full grid-cols-[240px_minmax(0,1fr)] min-[1200px]:grid-cols-[240px_minmax(0,1fr)_260px]">
      <Sidebar />
      <ChatView />
      <ContextPanel />
    </div>
  );
}
