import React, { useCallback, useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Check, ChevronDown } from "lucide-react";
import {
  computeSelectMenuLayout,
  findFirstEnabledIndex,
  findInitialActiveIndex,
  findLastEnabledIndex,
  getNextEnabledIndex,
  type SelectMenuLayout,
  type SelectOptionItem,
} from "../lib/selectMenu";

export type AppleSelectOption<T extends string | number = string> = SelectOptionItem<T>;

export interface AppleSelectProps<T extends string | number = string> {
  value: T;
  onChange: (value: T) => void;
  options: readonly AppleSelectOption<T>[];
  placeholder?: string;
  disabled?: boolean;
  "aria-label"?: string;
  title?: string;
  className?: string;
  menuClassName?: string;
  style?: React.CSSProperties;
  variant?: "default" | "ghost";
}

export function AppleSelect<T extends string | number = string>({
  value,
  onChange,
  options,
  placeholder = "请选择",
  disabled = false,
  "aria-label": ariaLabel,
  title,
  className = "",
  menuClassName = "",
  style,
  variant = "default",
}: AppleSelectProps<T>) {
  const listboxId = useId();
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const menuRef = useRef<HTMLDivElement | null>(null);
  const optionRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const [open, setOpen] = useState(false);
  const [activeIndex, setActiveIndex] = useState<number>(-1);
  const [layout, setLayout] = useState<SelectMenuLayout | null>(null);
  const scrollActiveIntoViewRef = useRef(false);

  const selectedOption = options.find((opt) => opt.value === value) ?? null;

  const measureAndPosition = useCallback(
    (allowCloseWhenOffscreen: boolean) => {
      const trigger = triggerRef.current;
      if (!trigger) return false;
      const rect = trigger.getBoundingClientRect();
      if (
        allowCloseWhenOffscreen &&
        (rect.width <= 0 ||
          rect.height <= 0 ||
          rect.bottom < 0 ||
          rect.top > window.innerHeight ||
          rect.right < 0 ||
          rect.left > window.innerWidth)
      ) {
        setOpen(false);
        return false;
      }
      const menuEl = menuRef.current;
      const next = computeSelectMenuLayout({
        triggerRect: rect,
        viewportWidth: window.innerWidth,
        viewportHeight: window.innerHeight,
        optionCount: options.length,
        measuredMenuWidth: menuEl ? menuEl.scrollWidth : undefined,
        measuredMenuHeight: menuEl ? menuEl.scrollHeight : undefined,
      });
      setLayout((prev) =>
        prev &&
        prev.placement === next.placement &&
        prev.left === next.left &&
        prev.top === next.top &&
        prev.minWidth === next.minWidth &&
        prev.maxHeight === next.maxHeight
          ? prev
          : next
      );
      return true;
    },
    [options.length]
  );

  const openMenu = useCallback(
    (initialIndex?: number) => {
      if (disabled) return;
      const trigger = triggerRef.current;
      if (!trigger) return;
      const rect = trigger.getBoundingClientRect();
      setLayout(
        computeSelectMenuLayout({
          triggerRect: rect,
          viewportWidth: window.innerWidth,
          viewportHeight: window.innerHeight,
          optionCount: options.length,
        })
      );
      setActiveIndex(
        initialIndex !== undefined ? initialIndex : findInitialActiveIndex(options, value)
      );
      setOpen(true);
    },
    [disabled, options, value]
  );

  const closeMenu = useCallback((restoreFocus = false) => {
    setOpen(false);
    if (restoreFocus) {
      triggerRef.current?.focus();
    }
  }, []);

  const commitOption = useCallback(
    (option: AppleSelectOption<T>) => {
      if (option.disabled) return;
      if (option.value !== value) {
        onChange(option.value);
      }
      closeMenu(true);
    },
    [value, onChange, closeMenu]
  );

  useEffect(() => {
    if (disabled && open) {
      setOpen(false);
    }
  }, [disabled, open]);

  // Measure actual portal menu size right after mount/options update to eliminate first-frame shift.
  useLayoutEffect(() => {
    if (!open) return;
    measureAndPosition(false);
  }, [open, options.length, measureAndPosition]);

  // Keep keyboard-highlighted option visible inside scrollable menu.
  useEffect(() => {
    if (!open || activeIndex < 0 || !scrollActiveIntoViewRef.current) return;
    scrollActiveIntoViewRef.current = false;
    optionRefs.current[activeIndex]?.scrollIntoView?.({ block: "nearest" });
  }, [open, activeIndex]);

  // Close on outside click, reposition on resize & external ancestor scroll (never close on internal menu scroll).
  useEffect(() => {
    if (!open) return;

    const onPointerDown = (e: PointerEvent) => {
      const target = e.target as Node | null;
      if (
        (triggerRef.current && target && triggerRef.current.contains(target)) ||
        (menuRef.current && target && menuRef.current.contains(target))
      ) {
        return;
      }
      setOpen(false);
    };

    const onResize = () => {
      measureAndPosition(true);
    };

    const onScroll = (e: Event) => {
      if (menuRef.current && e.target instanceof Node && menuRef.current.contains(e.target)) {
        return;
      }
      measureAndPosition(true);
    };

    document.addEventListener("pointerdown", onPointerDown, true);
    window.addEventListener("resize", onResize);
    window.addEventListener("scroll", onScroll, true);

    return () => {
      document.removeEventListener("pointerdown", onPointerDown, true);
      window.removeEventListener("resize", onResize);
      window.removeEventListener("scroll", onScroll, true);
    };
  }, [open, measureAndPosition]);

  const handleKeyDown = (e: React.KeyboardEvent<HTMLElement>) => {
    if (disabled) return;

    if (!open) {
      if (e.key === "ArrowDown") {
        e.preventDefault();
        openMenu(findInitialActiveIndex(options, value));
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        openMenu(findLastEnabledIndex(options));
      } else if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        openMenu();
      }
      return;
    }

    switch (e.key) {
      case "ArrowDown": {
        e.preventDefault();
        scrollActiveIntoViewRef.current = true;
        setActiveIndex((cur) => getNextEnabledIndex(options, cur, 1));
        break;
      }
      case "ArrowUp": {
        e.preventDefault();
        scrollActiveIntoViewRef.current = true;
        setActiveIndex((cur) => getNextEnabledIndex(options, cur, -1));
        break;
      }
      case "Home": {
        e.preventDefault();
        scrollActiveIntoViewRef.current = true;
        setActiveIndex(findFirstEnabledIndex(options));
        break;
      }
      case "End": {
        e.preventDefault();
        scrollActiveIntoViewRef.current = true;
        setActiveIndex(findLastEnabledIndex(options));
        break;
      }
      case "Enter":
      case " ": {
        e.preventDefault();
        const opt = options[activeIndex];
        if (opt && !opt.disabled) {
          commitOption(opt);
        } else {
          closeMenu(true);
        }
        break;
      }
      case "Escape": {
        e.preventDefault();
        e.stopPropagation();
        closeMenu(true);
        break;
      }
      case "Tab": {
        closeMenu(false);
        break;
      }
      default:
        break;
    }
  };

  const isCompact = /\btext-\[11px\]/.test(className);
  const baseTriggerClass =
    variant === "ghost"
      ? "inline-flex items-center justify-between gap-1.5 bg-transparent text-[var(--text-primary)] hover:bg-[var(--bg-hover)] focus:outline-none focus-visible:ring-2 focus-visible:ring-[var(--accent-soft)] transition-colors cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed"
      : `apple-input inline-flex items-center justify-between gap-1.5 focus:!shadow-none focus-visible:!shadow-[0_0_0_2px_var(--accent-soft)] cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed ${
          open ? "!border-[var(--accent)]" : ""
        }`;
  const optionRowSizingClass = isCompact
    ? "gap-1 px-1 py-1 text-[11px]"
    : "gap-1 px-1.5 py-1.5 text-xs";

  return (
    <>
      <button
        ref={triggerRef}
        type="button"
        role="combobox"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={open ? listboxId : undefined}
        aria-activedescendant={
          open && activeIndex >= 0 ? `${listboxId}-opt-${activeIndex}` : undefined
        }
        aria-label={ariaLabel}
        title={title}
        disabled={disabled}
        data-value={String(value)}
        style={style}
        onClick={() => {
          if (open) {
            closeMenu(false);
          } else {
            openMenu();
          }
        }}
        onKeyDown={handleKeyDown}
        className={`${baseTriggerClass} ${className}`.trim()}
      >
        <span className="min-w-0 truncate text-left">
          {selectedOption ? selectedOption.label : placeholder}
        </span>
        <ChevronDown
          className={`h-3 w-3 shrink-0 text-[var(--text-tertiary)] transition-transform duration-150 ${
            open ? "rotate-180" : ""
          }`}
        />
      </button>

      {open &&
        layout &&
        typeof document !== "undefined" &&
        createPortal(
          <div
            ref={menuRef}
            id={listboxId}
            role="listbox"
            aria-label={ariaLabel}
            onKeyDown={handleKeyDown}
            style={{
              position: "fixed",
              zIndex: 120,
              left: `${layout.left}px`,
              top: `${layout.top}px`,
              minWidth: `${layout.minWidth}px`,
              maxWidth: "calc(100vw - 16px)",
              maxHeight: `${layout.maxHeight}px`,
              overflowY: "auto",
            }}
            className={`fixed z-[120] overflow-y-auto rounded-xl border border-[var(--border)] bg-[var(--bg-elevated)] p-1 shadow-[var(--shadow-hover)] ${menuClassName}`.trim()}
          >
            {options.map((opt, idx) => {
              const isSelected = opt.value === value;
              const isActive = idx === activeIndex;
              return (
                <button
                  key={String(opt.value)}
                  ref={(el) => {
                    optionRefs.current[idx] = el;
                  }}
                  id={`${listboxId}-opt-${idx}`}
                  type="button"
                  role="option"
                  aria-selected={isSelected}
                  aria-disabled={opt.disabled || undefined}
                  disabled={opt.disabled}
                  onMouseDown={(e) => e.preventDefault()}
                  onMouseEnter={() => {
                    if (!opt.disabled) setActiveIndex(idx);
                  }}
                  onClick={() => commitOption(opt)}
                  className={`flex w-full items-center justify-between rounded-lg text-left transition-colors ${optionRowSizingClass} ${
                    opt.disabled
                      ? "cursor-not-allowed text-[var(--text-tertiary)] opacity-45"
                      : isSelected
                        ? "cursor-pointer bg-[var(--accent-soft)] font-semibold text-[var(--accent-text)]"
                        : isActive
                          ? "cursor-pointer bg-[var(--bg-hover)] text-[var(--text-primary)]"
                          : "cursor-pointer text-[var(--text-primary)] hover:bg-[var(--bg-hover)]"
                  }`}
                >
                  <span className="min-w-0 truncate">{opt.label}</span>
                  {isSelected && (
                    <Check className="h-3 w-3 shrink-0 text-[var(--accent)]" />
                  )}
                </button>
              );
            })}
          </div>,
          document.body
        )}
    </>
  );
}
