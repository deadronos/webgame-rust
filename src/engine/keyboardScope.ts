import { hasKeyBit } from "./keyState.ts";

export interface KeyboardEventLike {
  readonly code: string;
  readonly target: EventTarget | null;
  readonly repeat?: boolean;
  readonly isComposing?: boolean;
  readonly metaKey?: boolean;
  readonly ctrlKey?: boolean;
  readonly altKey?: boolean;
}

export interface ElementLike {
  readonly tagName?: string;
  readonly isContentEditable?: boolean;
  readonly parentElement?: ElementLike | null;
  getAttribute?(name: string): string | null;
}

export interface DocumentLike {
  readonly activeElement: ElementLike | null;
  querySelector(selector: string): ElementLike | null;
}

const EDITABLE_TAGS = new Set(["INPUT", "TEXTAREA", "SELECT"]);
const TEXT_ENTRY_ROLES = new Set(["textbox", "searchbox", "combobox", "spinbutton"]);
const INTERACTIVE_TAGS = new Set([
  "BUTTON",
  "INPUT",
  "SELECT",
  "TEXTAREA",
  "SUMMARY",
  "OPTION",
  "AUDIO",
  "VIDEO",
]);
const INTERACTIVE_ROLES = new Set([
  "button",
  "link",
  "checkbox",
  "radio",
  "switch",
  "tab",
  "menuitem",
  "menuitemcheckbox",
  "menuitemradio",
  "option",
  "slider",
  "spinbutton",
  "combobox",
  "textbox",
  "searchbox",
]);
/** Keys that a focused control uses natively (activation, navigation, text editing, or flight). */
const CONTROL_CONFLICT_CODES = new Set([
  "Space",
  "Enter",
  "NumpadEnter",
  "Tab",
  "Escape",
  "Home",
  "End",
  "PageUp",
  "PageDown",
  "Backspace",
  "Delete",
]);

function isControlConflictKey(code: string): boolean {
  return CONTROL_CONFLICT_CODES.has(code) || hasKeyBit(code);
}

function isElementLike(value: unknown): value is ElementLike {
  if (typeof value !== "object" || value === null) {
    return false;
  }
  const candidate = value as { tagName?: unknown };
  return typeof candidate.tagName === "string";
}

function resolveElement(value: unknown, fallback: ElementLike | null): ElementLike | null {
  if (isElementLike(value)) {
    return value;
  }
  return fallback;
}

function* elementChain(element: ElementLike | null): Generator<ElementLike> {
  let current = element;
  let guard = 0;
  while (current && guard < 128) {
    yield current;
    current = current.parentElement ?? null;
    guard += 1;
  }
}

function tagNameOf(element: ElementLike): string {
  return (element.tagName ?? "").toUpperCase();
}

function roleOf(element: ElementLike): string | null {
  const role = element.getAttribute?.("role");
  return role ? role.trim().toLowerCase() : null;
}

export function isEditableElement(element: ElementLike | null): boolean {
  for (const current of elementChain(element)) {
    if (EDITABLE_TAGS.has(tagNameOf(current))) {
      return true;
    }
    if (current.isContentEditable === true) {
      return true;
    }
    const contentEditable = current.getAttribute?.("contenteditable");
    if (contentEditable !== null && contentEditable !== undefined && contentEditable !== "false") {
      return true;
    }
    const role = roleOf(current);
    if (role !== null && TEXT_ENTRY_ROLES.has(role)) {
      return true;
    }
  }
  return false;
}

export function isInteractiveElement(element: ElementLike | null): boolean {
  for (const current of elementChain(element)) {
    const tag = tagNameOf(current);
    if (tag === "A") {
      const href = current.getAttribute?.("href");
      if (href !== null && href !== undefined) {
        return true;
      }
    } else if (INTERACTIVE_TAGS.has(tag)) {
      return true;
    }

    if (current.isContentEditable === true) {
      return true;
    }

    const role = roleOf(current);
    if (role !== null && INTERACTIVE_ROLES.has(role)) {
      return true;
    }

    const popover = current.getAttribute?.("popover");
    if (popover !== null && popover !== undefined) {
      return true;
    }
  }
  return false;
}

export function hasOpenDialog(doc: DocumentLike): boolean {
  return doc.querySelector("dialog[open]") !== null;
}

export function hasOpenPopover(doc: DocumentLike): boolean {
  try {
    return doc.querySelector(":popover-open") !== null;
  } catch {
    // Older environments may not support :popover-open; focused popover controls are still
    // covered by the interactive-element check.
    return false;
  }
}

export interface KeyboardScope {
  readonly editable: boolean;
  readonly interactive: boolean;
  readonly dialogOpen: boolean;
  readonly popoverOpen: boolean;
}

export function resolveKeyboardScope(event: KeyboardEventLike, doc: DocumentLike): KeyboardScope {
  const target = resolveElement(event.target, doc.activeElement);
  const activeElement = doc.activeElement;
  return {
    editable: isEditableElement(target) || isEditableElement(activeElement),
    interactive: isInteractiveElement(target) || isInteractiveElement(activeElement),
    dialogOpen: hasOpenDialog(doc),
    popoverOpen: hasOpenPopover(doc),
  };
}

/**
 * Global flight controls only run when focus is not in a text field, dialog, open popover, or
 * conflicting focused-control key. Letter/command shortcuts such as `H` remain usable on a
 * focused button (where they conflict with no native activation), while Space/Enter, navigation,
 * editing, and flight keys stay owned by the focused control. Key-up cleanup bypasses this so
 * movement keys can never remain stuck after focus moves.
 */
export function shouldHandleGameKeydown(event: KeyboardEventLike, doc: DocumentLike): boolean {
  if (event.isComposing === true) {
    return false;
  }
  const scope = resolveKeyboardScope(event, doc);
  if (scope.editable || scope.dialogOpen || scope.popoverOpen) {
    return false;
  }
  if (scope.interactive && isControlConflictKey(event.code)) {
    return false;
  }
  return true;
}

export function hasShortcutModifier(event: KeyboardEventLike): boolean {
  return event.metaKey === true || event.ctrlKey === true || event.altKey === true;
}
