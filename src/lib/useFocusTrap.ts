import { useEffect, useRef, type RefObject } from "react";

const FOCUSABLE_SELECTOR = [
  "button:not([disabled])",
  "input:not([disabled])",
  "select:not([disabled])",
  "textarea:not([disabled])",
  "a[href]",
  '[tabindex]:not([tabindex="-1"])',
].join(", ");

function focusableElements(container: HTMLElement): HTMLElement[] {
  return Array.from(
    container.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR),
  ).filter(
    (element) =>
      !element.hasAttribute("hidden") &&
      element.getAttribute("aria-hidden") !== "true" &&
      !element.closest('[hidden], [aria-hidden="true"]'),
  );
}

interface FocusTrapOptions {
  /** When false the trap is inert (hooks stay mounted). */
  active?: boolean;
  /** Called on Escape; prevents default and stops propagation. */
  onEscape?: () => void;
}

/**
 * Trap keyboard focus inside a dialog/confirmation panel while active, close on
 * Escape when requested, and restore focus to the previous element on release.
 */
export function useFocusTrap<T extends HTMLElement>(
  containerRef: RefObject<T | null>,
  { active = true, onEscape }: FocusTrapOptions = {},
) {
  const onEscapeRef = useRef(onEscape);
  onEscapeRef.current = onEscape;

  useEffect(() => {
    if (!active) return;
    const container = containerRef.current;
    if (!container) return;
    const previousFocus =
      document.activeElement instanceof HTMLElement
        ? document.activeElement
        : null;

    const focusInside = () => {
      const elements = focusableElements(container);
      const preferred = elements.find((element) =>
        element.hasAttribute("data-autofocus"),
      );
      const target = preferred ?? elements[0] ?? container;
      target.focus();
    };

    if (!container.contains(document.activeElement)) {
      focusInside();
    }

    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        if (onEscapeRef.current) {
          event.preventDefault();
          event.stopPropagation();
          onEscapeRef.current();
        }
        return;
      }
      if (event.key !== "Tab") return;
      const currentContainer = containerRef.current;
      if (!currentContainer) return;
      const elements = focusableElements(currentContainer);
      if (elements.length === 0) {
        event.preventDefault();
        currentContainer.focus();
        return;
      }
      const first = elements[0];
      const last = elements[elements.length - 1];
      const activeElement = document.activeElement;
      const inside =
        activeElement instanceof Node &&
        currentContainer.contains(activeElement);
      if (event.shiftKey) {
        if (!inside || activeElement === first) {
          event.preventDefault();
          last.focus();
        }
      } else if (!inside || activeElement === last) {
        event.preventDefault();
        first.focus();
      }
    };

    document.addEventListener("keydown", handleKeyDown, true);
    return () => {
      document.removeEventListener("keydown", handleKeyDown, true);
      if (previousFocus && previousFocus.isConnected) {
        previousFocus.focus();
      }
    };
  }, [active, containerRef]);
}
