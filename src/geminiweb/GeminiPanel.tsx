// Gemini's menu in Central (T-210): search, Google's sections, notebooks and the owner's chats.
// GeminiPanel is the right column; GeminiPanelMenu holds the same in one menu for a narrow view.
// GeminiWebView shows them beside Central's chat and beside Google's page alike, so a click always
// leads back. Mockup: brain/design/mockups/gemini-chat-menu.html.
import { useState } from "react";
import { Button, Menu, MenuButton, MenuGroup, MenuItem, MenuNote, NavItem } from "../ui";
import { MORE_SECTIONS, notebookPath, SECTIONS, type GeminiChat } from "./chat";

export interface GeminiPanelProps {
  gemini: GeminiChat;
  /** The open section's path, or null while a chat shows. */
  section: string | null;
  onOpenSection: (path: string) => void;
  onOpenChat: (id: string) => void;
  onNewChat: () => void;
}

const heading = "text-[11px] font-medium text-text-muted";

export function GeminiPanel({ gemini, section, onOpenSection, onOpenChat, onNewChat }: GeminiPanelProps) {
  const [unfolded, setUnfolded] = useState(false);
  // An open section stays visible, also when it sits under More.
  const more = unfolded || MORE_SECTIONS.some((s) => s.path === section);
  return (
    <aside aria-label="Gemini menu" className="hidden w-66 shrink-0 flex-col border-l border-line @3xl:flex">
      <div className="flex shrink-0 items-center justify-between gap-2 pt-3.5 pr-3 pb-2 pl-4">
        <h2 className="truncate text-[13px] font-semibold text-text">Gemini</h2>
        <Button size="sm" icon="plus" onClick={onNewChat}>
          New chat
        </Button>
      </div>
      <div className="flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto px-2 pb-3 *:shrink-0">
        {SECTIONS.map((s) => (
          <NavItem
            key={s.path}
            icon={s.icon}
            label={s.label}
            current={section === s.path}
            onClick={() => onOpenSection(s.path)}
          />
        ))}
        <NavItem icon="more" label="More" expanded={more} onClick={() => setUnfolded(!more)} />
        {more &&
          MORE_SECTIONS.map((s) => (
            <NavItem
              key={s.path}
              icon={s.icon}
              label={s.label}
              current={section === s.path}
              onClick={() => onOpenSection(s.path)}
            />
          ))}
        <div className="flex items-center justify-between pt-3 pl-2">
          <h3 className={heading}>Notebooks</h3>
          <Button
            variant="ghost"
            size="sm"
            iconOnly
            icon="plus"
            aria-label="New notebook"
            onClick={() => onOpenSection(notebookPath("create"))}
          />
        </div>
        {gemini.notebooks.length === 0 ? (
          <p className="px-2 py-1 text-[12px] text-text-muted">No notebooks yet</p>
        ) : (
          gemini.notebooks.map((n) => (
            <NavItem
              key={n.id}
              icon="file"
              label={n.title}
              title={n.title}
              current={section === notebookPath(n.id)}
              onClick={() => onOpenSection(notebookPath(n.id))}
            />
          ))
        )}
        <h3 className={`${heading} px-2 pt-4 pb-1`}>Your Gemini chats</h3>
        {gemini.chats.length === 0 ? (
          <p className="px-2 py-1 text-[12px] text-text-muted">No chats yet</p>
        ) : (
          gemini.chats.map((c) => (
            <NavItem
              key={c.id}
              label={c.title}
              title={c.title}
              current={section === null && gemini.chatId === c.id}
              onClick={() => onOpenChat(c.id)}
            />
          ))
        )}
      </div>
    </aside>
  );
}

export function GeminiPanelMenu({ gemini, section, onOpenSection, onOpenChat, onNewChat }: GeminiPanelProps) {
  return (
    <div className="flex shrink-0 items-center gap-1.5 @3xl:hidden">
      <Menu
        label="Gemini menu"
        placement="bottom-end"
        width={260}
        trigger={(trigger) => (
          <MenuButton trigger={trigger} icon="list" size="sm">
            Menu
          </MenuButton>
        )}
      >
        {[...SECTIONS, ...MORE_SECTIONS].map((s) => (
          <MenuItem key={s.path} icon={s.icon} checked={section === s.path} onSelect={() => onOpenSection(s.path)}>
            {s.label}
          </MenuItem>
        ))}
        <MenuGroup label="Notebooks">
          {gemini.notebooks.map((n) => (
            <MenuItem
              key={n.id}
              checked={section === notebookPath(n.id)}
              onSelect={() => onOpenSection(notebookPath(n.id))}
            >
              {n.title}
            </MenuItem>
          ))}
          <MenuItem icon="plus" onSelect={() => onOpenSection(notebookPath("create"))}>
            New notebook
          </MenuItem>
        </MenuGroup>
        <MenuGroup label="Your Gemini chats">
          {gemini.chats.length === 0 && <MenuNote>No chats yet</MenuNote>}
          {gemini.chats.map((c) => (
            <MenuItem key={c.id} checked={section === null && gemini.chatId === c.id} onSelect={() => onOpenChat(c.id)}>
              {c.title}
            </MenuItem>
          ))}
        </MenuGroup>
      </Menu>
      <Button size="sm" iconOnly icon="plus" aria-label="New chat" onClick={onNewChat} />
    </div>
  );
}
