import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";

// Mount outside the scroll container so hints can cross panel and dialog edges.
export function SettingHint({ text, name }: { text: string; name: string }) {
  const id = useId();
  const trigger = useRef<HTMLButtonElement>(null);
  const popup = useRef<HTMLSpanElement>(null);
  const [pending, setPending] = useState(false);
  const [visible, setVisible] = useState(false);

  const dismiss = () => { setPending(false); setVisible(false); };
  useEffect(() => {
    if (!pending) return;
    const timer = window.setTimeout(() => setVisible(true), 1000);
    const escape = (event: KeyboardEvent) => {
      if (event.key === "Escape") { event.preventDefault(); dismiss(); }
    };
    window.addEventListener("scroll", dismiss, true);
    window.addEventListener("resize", dismiss);
    window.addEventListener("blur", dismiss);
    window.addEventListener("keydown", escape, true);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener("scroll", dismiss, true);
      window.removeEventListener("resize", dismiss);
      window.removeEventListener("blur", dismiss);
      window.removeEventListener("keydown", escape, true);
    };
  }, [pending]);

  useLayoutEffect(() => {
    if (!visible || !trigger.current || !popup.current) return;
    const anchor = trigger.current.getBoundingClientRect();
    const tip = popup.current;
    const x = anchor.left + (anchor.width - tip.offsetWidth) / 2;
    const y = anchor.bottom + 8;
    tip.style.left = Math.max(10, Math.min(x, innerWidth - tip.offsetWidth - 10)) + "px";
    tip.style.top = Math.max(10, y + tip.offsetHeight < innerHeight - 10
      ? y : anchor.top - tip.offsetHeight - 8) + "px";
  }, [visible, text]);

  return <>
    <button type="button" ref={trigger} aria-label={name} aria-describedby={visible ? id : undefined}
      className="inline-grid size-5 shrink-0 cursor-help place-items-center rounded-full text-slate-400 hover:bg-violet-50 hover:text-violet-700 focus-visible:ring-2 focus-visible:ring-violet-400"
      onMouseEnter={() => setPending(true)} onMouseLeave={dismiss}
      onFocus={() => setPending(true)} onBlur={dismiss}
      onClick={event => { event.preventDefault(); event.stopPropagation(); }}>
      <svg aria-hidden="true" viewBox="0 0 20 20" className="size-4" stroke="currentColor" fill="none" strokeWidth="1.6" strokeLinecap="round">
        <circle cx="10" cy="10" r="8" /><path d="M10 9v5M10 6v.2" />
      </svg>
    </button>
    {visible && createPortal(<span ref={popup} role="tooltip" id={id}
      className="pointer-events-none fixed z-[100] w-max max-w-[min(320px,90vw)] rounded-lg bg-slate-900 px-3 py-2 text-xs leading-5 whitespace-pre-line text-white shadow-lg [overflow-wrap:anywhere]">{text}</span>, document.body)}
  </>;
}

export function SettingTitle({ name, hint, htmlFor }: { name: string; hint?: string; htmlFor?: string }) {
  return <span className="flex items-center gap-1">
    {htmlFor ? <label htmlFor={htmlFor}>{name}</label> : name}
    {hint && <SettingHint name={name} text={hint} />}
  </span>;
}
