import {
  useRef,
  type HTMLAttributes,
  type ReactNode,
} from "react";
import { useFocusTrap } from "./useFocusTrap";

interface FocusTrapProps extends HTMLAttributes<HTMLDivElement> {
  onEscape?: () => void;
  children: ReactNode;
}

/**
 * Dialog/confirmation container that traps Tab focus, handles Escape, and
 * restores focus on unmount.
 */
export function FocusTrap({ onEscape, children, ...rest }: FocusTrapProps) {
  const ref = useRef<HTMLDivElement>(null);
  useFocusTrap(ref, { active: true, onEscape });
  return (
    <div ref={ref} tabIndex={-1} {...rest}>
      {children}
    </div>
  );
}
