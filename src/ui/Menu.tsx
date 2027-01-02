// Menu (COMPONENTS.md "Menu"): a floating list for picking one item or for row actions.
// Opens beside its trigger in a portal (so table and scroll containers never clip it) and
// flips above or below to stay on screen. Keyboard: arrows, Home and End move, Enter or Space
// picks, Esc closes and returns focus to the trigger, Tab closes (or, with `trapTab`, moves through
// every control in the menu and its flyout, wrapping round, for menus that hold chips, switches
// and a search box as well as items).
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";
import { Button } from "./Button";
import { Icon, type IconName } from "./icons";
import { ProviderMark } from "./ProviderMark";
import type { Provider } from "../lib/providers";
import { SwitchTrack } from "./Switch";

/** Props the trigger element must spread so the menu can open from it and stay in sync. */
export type MenuTriggerProps = {
  ref: (el: HTMLButtonElement | null) => void;
  onClick: () => void;
  "aria-haspopup": "menu";
  "aria-expanded": boolean;
  "aria-controls"?: string;
};

type Placement = "bottom-start" | "bottom-end" | "top-start" | "top-end";

/** `relayout` re-places the open menu after its content changed height (a group folded). */
const MenuContext = createContext<{ close: () => void; relayout: () => void } | null>(null);

/** Allows custom footer controls inside a `Menu` to close the menu portal cleanly. */
export function useMenuClose(): (() => void) | null {
  return useContext(MenuContext)?.close ?? null;
}

const GAP = 6;
const EDGE = 8;
const ITEM_SELECTOR = '[role^="menuitem"]:not([aria-disabled="true"])';

export function Menu({
  trigger,
  placement = "bottom-start",
  width: wanted = 200,
  label,
  onOpen,
  reserveRight = 0,
  trapTab = false,
  children,
}: {
  trigger: (props: MenuTriggerProps) => ReactNode;
  /** Preferred side; the menu flips when that side has no room. */
  placement?: Placement;
  width?: number;
  /** Accessible name of the menu. */
  label: string;
  onOpen?: () => void;
  /** Pixels to keep free on the right of the menu, for a `MenuFlyout` beside it: the menu shifts left. */
  reserveRight?: number;
  /** Tab and Shift+Tab move through all the controls in the menu instead of closing it. */
  trapTab?: boolean;
  children: ReactNode;
}) {
  // Never wider than the screen, which only happens on a phone (T-189).
  const width = typeof window === "undefined" ? wanted : Math.min(wanted, window.innerWidth - 2 * EDGE);
  const [open, setOpen] = useState(false);
  const [position, setPosition] = useState<{ top: number; left: number; maxHeight: number } | null>(null);
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  const menuId = useId();
  const [layout, setLayout] = useState(0);
  const relayout = useCallback(() => setLayout((n) => n + 1), []);
  const focused = useRef(false);

  const close = useCallback((refocus = true) => {
    setOpen(false);
    setPosition(null);
    focused.current = false;
    if (refocus) triggerRef.current?.focus();
  }, []);

  const toggle = () => {
    if (open) {
      close();
      return;
    }
    onOpen?.();
    setOpen(true);
  };

  // Place the menu once it has rendered and its height is known.
  useLayoutEffect(() => {
    if (!open || !triggerRef.current || !menuRef.current) return;
    const anchor = triggerRef.current.getBoundingClientRect();
    const height = menuRef.current.scrollHeight;
    const below = window.innerHeight - anchor.bottom - GAP - EDGE;
    const above = anchor.top - GAP - EDGE;
    const wantsTop = placement.startsWith("top");
    const top = wantsTop ? above >= height || above > below : !(below >= height || below >= above);
    const maxHeight = Math.max(120, top ? above : below);
    const shown = Math.min(height, maxHeight);
    const left = (placement.endsWith("end") ? anchor.right - width : anchor.left) - reserveRight;
    setPosition({
      top: top ? anchor.top - GAP - shown : anchor.bottom + GAP,
      left: Math.min(Math.max(EDGE, left), window.innerWidth - width - reserveRight - EDGE),
      maxHeight,
    });
  }, [open, placement, width, layout, reserveRight]);

  // Re-place the menu whenever its height changes: a group folded, or its items loaded late.
  useEffect(() => {
    const el = menuRef.current;
    if (!open || !el || typeof ResizeObserver === "undefined") return;
    let last = el.offsetHeight;
    const ro = new ResizeObserver(() => {
      if (el.offsetHeight !== last) {
        last = el.offsetHeight;
        relayout();
      }
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, [open, relayout]);

  // Focus the first item once per opening, and close on an outside click, a scroll or a resize.
  useEffect(() => {
    if (!open || !position) return;
    if (!focused.current) {
      focused.current = true;
      menuRef.current?.querySelector<HTMLElement>(ITEM_SELECTOR)?.focus();
    }
    const onPointer = (e: MouseEvent) => {
      const target = e.target as Node;
      if (!menuRef.current?.contains(target) && !triggerRef.current?.contains(target)) close(false);
    };
    const onScroll = (e: Event) => {
      if (!menuRef.current?.contains(e.target as Node)) close(false);
    };
    const onResize = () => close(false);
    document.addEventListener("mousedown", onPointer);
    window.addEventListener("scroll", onScroll, true);
    window.addEventListener("resize", onResize);
    return () => {
      document.removeEventListener("mousedown", onPointer);
      window.removeEventListener("scroll", onScroll, true);
      window.removeEventListener("resize", onResize);
    };
  }, [open, position, close]);

  function onKeyDown(e: KeyboardEvent<HTMLDivElement>) {
    const items = Array.from(menuRef.current?.querySelectorAll<HTMLElement>(ITEM_SELECTOR) ?? []);
    const index = items.indexOf(document.activeElement as HTMLElement);
    const focusAt = (i: number) => items[(i + items.length) % items.length]?.focus();
    switch (e.key) {
      case "ArrowDown":
        e.preventDefault();
        focusAt(index + 1);
        break;
      case "ArrowUp":
        e.preventDefault();
        focusAt(index - 1);
        break;
      case "Home":
        e.preventDefault();
        focusAt(0);
        break;
      case "End":
        e.preventDefault();
        focusAt(items.length - 1);
        break;
      case "Escape":
        e.preventDefault();
        e.stopPropagation();
        close();
        break;
      case "Tab": {
        if (!trapTab) {
          close(false);
          break;
        }
        const all = Array.from(
          menuRef.current?.querySelectorAll<HTMLElement>(
            'button:not([disabled]), input:not([disabled]), [role^="menuitem"]:not([aria-disabled="true"]), [role="switch"]',
          ) ?? [],
        ).filter(
          (el, i, list) =>
            list.indexOf(el) === i &&
            el.offsetParent !== null &&
            !el.hasAttribute("disabled") &&
            el.getAttribute("aria-disabled") !== "true",
        );
        if (all.length === 0) break;
        e.preventDefault();
        const at = all.indexOf(document.activeElement as HTMLElement);
        const next = at < 0 ? (e.shiftKey ? all.length - 1 : 0) : e.shiftKey ? at - 1 : at + 1;
        all[(next + all.length) % all.length].focus();
        break;
      }
    }
  }

  return (
    <>
      {trigger({
        ref: (el) => {
          triggerRef.current = el;
        },
        onClick: toggle,
        "aria-haspopup": "menu",
        "aria-expanded": open,
        "aria-controls": open ? menuId : undefined,
      })}
      {open &&
        createPortal(
          <MenuContext.Provider value={{ close, relayout }}>
            <div
              ref={menuRef}
              id={menuId}
              role="menu"
              aria-label={label}
              onKeyDown={onKeyDown}
              style={{
                width,
                top: position?.top ?? 0,
                left: position?.left ?? 0,
                maxHeight: position?.maxHeight,
                visibility: position ? "visible" : "hidden",
              }}
              className="fixed z-50 overflow-y-auto rounded-lg border border-line-strong bg-surface-overlay p-1 shadow-overlay"
            >
              {children}
            </div>
          </MenuContext.Provider>,
          document.body,
        )}
    </>
  );
}

/**
 * One choice. With `checked` it is a radio item that shows a check when picked. Selecting it
 * runs `onSelect` and closes the menu.
 */
export function MenuItem({
  onSelect,
  icon,
  provider,
  checked,
  multiple = false,
  hint,
  description,
  shortcut,
  tone = "default",
  disabled = false,
  children,
}: {
  onSelect: () => void;
  icon?: IconName;
  provider?: Provider;
  checked?: boolean;
  /** With `checked`: several rows of the menu can be ticked, not just one. */
  multiple?: boolean;
  /** Short text at the end of the row, such as a path or a count. */
  hint?: ReactNode;
  /** A second line under the label. */
  description?: ReactNode;
  shortcut?: string;
  tone?: "default" | "danger";
  disabled?: boolean;
  children: ReactNode;
}) {
  const menu = useContext(MenuContext);
  const radio = checked !== undefined;
  return (
    <button
      type="button"
      role={radio ? (multiple ? "menuitemcheckbox" : "menuitemradio") : "menuitem"}
      aria-checked={radio ? checked : undefined}
      aria-disabled={disabled || undefined}
      tabIndex={-1}
      onClick={() => {
        if (disabled) return;
        menu?.close();
        onSelect();
      }}
      className={`flex w-full items-center gap-2 rounded-sm px-2 text-left text-[13px] outline-none ${
        description ? "py-1.5" : "h-[30px]"
      } ${
        disabled
          ? "cursor-default text-text-muted"
          : tone === "danger"
            ? "text-danger hover:bg-danger-tint focus:bg-danger-tint"
            : "text-text-secondary hover:bg-surface-raised hover:text-text focus:bg-surface-raised focus:text-text"
      }`}
    >
      {radio && (
        <Icon
          name="check"
          size={14}
          className={`shrink-0 ${description ? "mt-0.5 self-start" : ""} ${checked ? "" : "invisible"}`}
        />
      )}
      {provider && <ProviderMark provider={provider} size="sm" />}
      {icon && <Icon name={icon} size={14} className="shrink-0" />}
      <span className="min-w-0 flex-1">
        <span className="block truncate">{children}</span>
        {description && <span className="block text-[11px] text-text-muted">{description}</span>}
      </span>
      {hint && <span className="max-w-[55%] shrink-0 truncate text-[11px] text-text-muted">{hint}</span>}
      {shortcut && <span className="shrink-0 font-mono text-[10px] text-text-muted">{shortcut}</span>}
    </button>
  );
}

/**
 * A setting that flips on and off inside a menu, with a switch at the end of the row. Unlike
 * `MenuItem` it does not close the menu, so the owner sees the effect and can carry on. The
 * switch is only a picture of the row's state: the row itself is the control
 * (`menuitemcheckbox`, so arrows, Enter and Space work as for any item).
 */
export function MenuSwitch({
  checked,
  onChange,
  icon,
  description,
  disabled = false,
  children,
}: {
  checked: boolean;
  onChange: (next: boolean) => void;
  icon?: IconName;
  description?: ReactNode;
  disabled?: boolean;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      role="menuitemcheckbox"
      aria-checked={checked}
      aria-disabled={disabled || undefined}
      tabIndex={-1}
      onClick={() => {
        if (!disabled) onChange(!checked);
      }}
      className={`flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-[13px] outline-none ${
        disabled
          ? "cursor-default text-text-muted"
          : "text-text-secondary hover:bg-surface-raised hover:text-text focus:bg-surface-raised focus:text-text"
      }`}
    >
      {icon && <Icon name={icon} size={14} className="shrink-0" />}
      <span className="min-w-0 flex-1">
        <span className="block truncate">{children}</span>
        {description && <span className="block text-[11px] text-text-muted">{description}</span>}
      </span>
      <SwitchTrack checked={checked} disabled={disabled} />
    </button>
  );
}

/**
 * A labelled group of items, with an optional note such as why the group is empty. With
 * `onToggle` the heading is a menu item that folds the group (T-033) without closing the
 * menu; a folded group shows `summary` (a count or the current pick) beside its label. With
 * `icon` and `description` the heading looks like the menu's own rows (the branch menu's "This
 * branch", T-228) instead of a quiet heading.
 */
export function MenuGroup({
  label,
  note,
  children,
  collapsed = false,
  onToggle,
  summary,
  icon,
  description,
}: {
  label: string;
  note?: ReactNode;
  children?: ReactNode;
  collapsed?: boolean;
  onToggle?: () => void;
  summary?: ReactNode;
  icon?: IconName;
  description?: ReactNode;
}) {
  const menu = useContext(MenuContext);
  return (
    <div role="group" aria-label={label}>
      {onToggle ? (
        <button
          type="button"
          role="menuitem"
          aria-expanded={!collapsed}
          tabIndex={-1}
          onClick={() => {
            onToggle();
            menu?.relayout();
          }}
          className={
            icon
              ? "flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-[13px] text-text-secondary outline-none hover:bg-surface-raised hover:text-text focus:bg-surface-raised focus:text-text"
              : "flex w-full items-center gap-1.5 rounded-sm px-2 pt-2 pb-1 text-left text-[11px] text-text-muted outline-none hover:bg-surface-raised hover:text-text-secondary focus:bg-surface-raised focus:text-text-secondary"
          }
        >
          {icon ? (
            <>
              <Icon name={icon} size={14} className="shrink-0" />
              <span className="min-w-0 flex-1">
                <span className="block truncate">{label}</span>
                {description && <span className="block text-[11px] text-text-muted">{description}</span>}
              </span>
              <Icon name={collapsed ? "chev-r" : "chev-d"} size={14} className="shrink-0 text-text-muted" />
            </>
          ) : (
            <>
              <Icon name={collapsed ? "chev-r" : "chev-d"} size={12} className="shrink-0" />
              <span className="min-w-0 truncate">{label}</span>
              {collapsed && summary && <span className="ml-auto max-w-[55%] shrink-0 truncate">{summary}</span>}
            </>
          )}
        </button>
      ) : (
        <p className="px-2 pt-2 pb-1 text-[11px] text-text-muted">{label}</p>
      )}
      {!collapsed && note && <p className="px-2 pb-1 text-[12px] text-text-muted">{note}</p>}
      {!collapsed && children}
    </div>
  );
}

export function MenuSeparator() {
  return <div role="separator" className="my-1 border-t border-line" />;
}

/** Plain text inside a menu: a loading line or a short explanation. */
export function MenuNote({ children }: { children: ReactNode }) {
  return <p className="px-2 py-1.5 text-[12px] text-text-muted">{children}</p>;
}

/** A picker's trigger: a small ghost button with an icon, the current value and a chevron. */
export function MenuButton({
  trigger,
  icon,
  children,
  title,
  tooltip,
  size = "sm",
  "aria-label": ariaLabel,
  fit,
}: {
  trigger: MenuTriggerProps;
  icon: IconName;
  children: ReactNode;
  title?: string;
  /** A floating label that wraps inside its box (a long path); wins over `title`. */
  tooltip?: ReactNode;
  size?: "sm" | "md" | "lg";
  "aria-label"?: string;
  /**
   * For a button in a row that fits itself (composer/fitRow.ts). The label becomes its icon from
   * step `iconAt`. `name` marks a name (folder) that shortens with "…" down to a floor first;
   * `short` is a one-word form shown from step `short.from` until the icon takes over.
   */
  fit?: { iconAt: number; name?: boolean; short?: { text: string; from: number } };
}) {
  if (fit) {
    const { iconAt, name, short } = fit;
    return (
      <Button
        {...trigger}
        variant="ghost"
        size={size}
        icon={icon}
        title={tooltip ? undefined : title}
        tooltip={tooltip}
        aria-label={ariaLabel}
        className={`min-w-0 ${name ? "shrink!" : "shrink-0"}`}
        data-fit-btn={name ? "" : undefined}
      >
        {name ? (
          <span className="fit-name" data-fit-hide={iconAt}>
            {children}
          </span>
        ) : short ? (
          <>
            <span data-fit-hide={short.from}>{children}</span>
            <span data-fit-only={`${short.from}-${iconAt - 1}`} style={{ display: "none" }}>
              {short.text}
            </span>
          </>
        ) : (
          <span data-fit-hide={iconAt}>{children}</span>
        )}
        <span className="inline-flex shrink-0" data-fit-hide={iconAt}>
          <Icon name="chev-d" size={12} className="text-text-muted" />
        </span>
      </Button>
    );
  }
  return (
    <Button
      {...trigger}
      variant="ghost"
      size={size}
      icon={icon}
      title={tooltip ? undefined : title}
      tooltip={tooltip}
      aria-label={ariaLabel}
      className="min-w-0 shrink!"
    >
      <span className="truncate">{children}</span>
      <Icon name="chev-d" size={12} className="shrink-0 text-text-muted" />
    </Button>
  );
}
