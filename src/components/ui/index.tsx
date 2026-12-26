// Shared component vocabulary. One button shape, one control height (32px),
// one radius scale (6 / 8 / 12 / 16), every state styled from tokens.
import { Loader2 } from "lucide-react";
import { forwardRef, useEffect, useLayoutEffect, useRef, useState, type ButtonHTMLAttributes, type ReactNode } from "react";

export function cx(...c: (string | false | null | undefined)[]) {
  return c.filter(Boolean).join(" ");
}

type Variant = "primary" | "secondary" | "ghost" | "danger";

const VARIANT: Record<Variant, string> = {
  primary: "bg-accent text-accent-fg hover:bg-accent-hover",
  secondary: "bg-raised text-fg border border-line hover:border-line-strong hover:bg-surface",
  ghost: "text-muted hover:text-fg hover:bg-raised",
  danger: "bg-danger-soft text-danger hover:bg-danger hover:text-accent-fg",
};

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: Variant;
  size?: "sm" | "md";
  loading?: boolean;
  icon?: ReactNode;
}

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(function Button(
  { variant = "secondary", size = "md", loading, icon, className, children, disabled, ...rest },
  ref,
) {
  return (
    <button
      ref={ref}
      type="button"
      disabled={disabled || loading}
      className={cx(
        "inline-flex shrink-0 items-center justify-center gap-1.5 rounded-lg font-medium whitespace-nowrap transition-colors duration-150",
        "disabled:pointer-events-none disabled:opacity-45",
        size === "sm" ? "h-7 px-2.5 text-[13px]" : "h-8 px-3 text-[13px]",
        VARIANT[variant],
        className,
      )}
      {...rest}
    >
      {loading ? <Loader2 className="size-3.5 animate-spin" aria-hidden /> : icon}
      {children}
    </button>
  );
});

export interface IconButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  label: string;
  size?: "sm" | "md";
  active?: boolean;
}

export const IconButton = forwardRef<HTMLButtonElement, IconButtonProps>(function IconButton(
  { label, size = "md", active, className, children, ...rest },
  ref,
) {
  return (
    <button
      ref={ref}
      type="button"
      aria-label={label}
      title={label}
      className={cx(
        "inline-flex shrink-0 items-center justify-center rounded-lg text-muted transition-colors duration-150 hover:bg-raised hover:text-fg",
        "disabled:pointer-events-none disabled:opacity-40",
        size === "sm" ? "size-7" : "size-8",
        active && "bg-raised text-fg",
        className,
      )}
      {...rest}
    >
      {children}
    </button>
  );
});

export function Toggle({
  checked,
  onChange,
  label,
  disabled,
}: {
  checked: boolean;
  onChange: (v: boolean) => void;
  label: string;
  disabled?: boolean;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={cx(
        "relative inline-flex h-5 w-9 shrink-0 items-center rounded-full transition-colors duration-200",
        "disabled:opacity-45",
        checked ? "bg-accent" : "bg-line-strong",
      )}
    >
      <span
        className={cx(
          "inline-block size-4 rounded-full bg-white shadow-sm transition-transform duration-200 ease-out",
          checked ? "translate-x-[18px]" : "translate-x-0.5",
        )}
      />
    </button>
  );
}

export const inputClass =
  "h-8 w-full rounded-lg border border-line bg-surface px-2.5 text-[13px] text-fg placeholder:text-faint outline-none transition-colors hover:border-line-strong focus:border-accent focus-visible:outline-none";

export function Select<T extends string>({
  value,
  onChange,
  options,
  label,
  className,
}: {
  value: T;
  onChange: (v: T) => void;
  options: { value: T; label: string }[];
  label: string;
  className?: string;
}) {
  return (
    <select
      aria-label={label}
      value={value}
      onChange={(e) => onChange(e.target.value as T)}
      className={cx(inputClass, "w-auto min-w-36 cursor-pointer appearance-none bg-[length:12px] bg-[right_10px_center] bg-no-repeat pr-8", className)}
      style={{
        backgroundImage:
          "url(\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%23999' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpath d='m6 9 6 6 6-6'/%3E%3C/svg%3E\")",
      }}
    >
      {options.map((o) => (
        <option key={o.value} value={o.value}>
          {o.label}
        </option>
      ))}
    </select>
  );
}

/** Segmented control (Claude's theme picker style). */
export function Segmented<T extends string>({
  value,
  onChange,
  options,
  label,
}: {
  value: T;
  onChange: (v: T) => void;
  options: { value: T; label: string; icon?: ReactNode }[];
  label: string;
}) {
  return (
    <div role="radiogroup" aria-label={label} className="inline-flex rounded-lg border border-line bg-surface p-0.5">
      {options.map((o) => (
        <button
          key={o.value}
          type="button"
          role="radio"
          aria-checked={value === o.value}
          onClick={() => onChange(o.value)}
          className={cx(
            "inline-flex h-7 items-center gap-1.5 rounded-md px-3 text-[13px] transition-colors duration-150",
            value === o.value ? "bg-raised text-fg shadow-sm" : "text-muted hover:text-fg",
          )}
        >
          {o.icon}
          {o.label}
        </button>
      ))}
    </div>
  );
}

/** Settings row: label and help on the left, control on the right. */
export function Row({ label, help, children, htmlFor }: { label: ReactNode; help?: ReactNode; children?: ReactNode; htmlFor?: string }) {
  return (
    <div className="flex min-h-12 items-center gap-6 py-3">
      <div className="min-w-0 flex-1">
        {htmlFor ? (
          <label htmlFor={htmlFor} className="text-[14px] text-fg">
            {label}
          </label>
        ) : (
          <div className="text-[14px] text-fg">{label}</div>
        )}
        {help && <div className="mt-0.5 text-[13px] leading-snug text-faint">{help}</div>}
      </div>
      {children !== undefined && <div className="flex shrink-0 items-center gap-2">{children}</div>}
    </div>
  );
}

export function Section({ title, help, children, actions }: { title?: string; help?: ReactNode; children: ReactNode; actions?: ReactNode }) {
  return (
    <section className="mb-9 last:mb-0">
      {(title || help || actions) && (<div className="mb-1 flex items-end gap-3">
        <div className="min-w-0 flex-1">
          {title && <h3 className="text-[15px] font-semibold text-fg">{title}</h3>}
          {help && <p className="mt-1 text-[13px] leading-snug text-faint">{help}</p>}
        </div>
        {actions}
      </div>)}
      <div className="divide-y divide-line">{children}</div>
    </section>
  );
}

export function Avatar({ name, size = 28 }: { name: string; size?: number }) {
  const initial = (name.trim()[0] ?? "S").toUpperCase();
  return (
    <span
      aria-hidden
      style={{ width: size, height: size, fontSize: size * 0.42 }}
      className="inline-flex shrink-0 items-center justify-center rounded-full bg-accent font-semibold text-accent-fg"
    >
      {initial}
    </span>
  );
}

export function Badge({ tone = "neutral", children }: { tone?: "neutral" | "accent" | "success" | "danger" | "warning"; children: ReactNode }) {
  const t = {
    neutral: "bg-raised text-muted",
    accent: "bg-accent-soft text-accent",
    success: "bg-success-soft text-success",
    danger: "bg-danger-soft text-danger",
    warning: "bg-warning-soft text-warning",
  }[tone];
  return <span className={cx("inline-flex h-5 items-center rounded-md px-1.5 text-[11px] font-medium", t)}>{children}</span>;
}

/** Close on outside click / Escape. */
export function useDismiss(open: boolean, onClose: () => void) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) onClose();
    };
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey);
    };
  }, [open, onClose]);
  return ref;
}

/** Top edge of the nearest ancestor that clips its content (or the window). */
function clipTop(el: HTMLElement): number {
  for (let p = el.parentElement; p; p = p.parentElement) {
    const o = getComputedStyle(p).overflowY;
    if (o === "auto" || o === "scroll" || o === "hidden") return Math.max(0, p.getBoundingClientRect().top);
  }
  return 0;
}

/**
 * Max height for a menu that opens upward from `anchor`, so it never runs
 * past the top of the window or a scrolling parent. `gap` is the space
 * between the anchor's bottom edge and the menu's bottom edge.
 */
export function useMenuMaxHeight(anchor: React.RefObject<HTMLElement | null>, open: boolean, gap = 40, min = 160) {
  const [maxHeight, setMaxHeight] = useState<number>();
  useLayoutEffect(() => {
    if (!open) return;
    const measure = () => {
      const el = anchor.current;
      if (!el) return;
      const r = el.getBoundingClientRect();
      // jsdom reports zero-size rects; leave the height unset there.
      if (r.bottom === 0 && r.height === 0) return;
      setMaxHeight(Math.max(min, Math.floor(r.bottom - gap - clipTop(el) - 12)));
    };
    measure();
    window.addEventListener("resize", measure);
    return () => window.removeEventListener("resize", measure);
  }, [anchor, open, gap, min]);
  return maxHeight;
}

export function Empty({ icon, title, children }: { icon: ReactNode; title: string; children?: ReactNode }) {
  return (
    <div className="flex flex-col items-center rounded-xl border border-dashed border-line px-6 py-10 text-center">
      <div className="mb-3 text-faint">{icon}</div>
      <div className="text-[14px] font-medium text-fg">{title}</div>
      {children && <div className="mt-1 max-w-sm text-[13px] leading-snug text-faint">{children}</div>}
    </div>
  );
}
