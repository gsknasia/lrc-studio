import { useEffect, useMemo, useRef, useState } from "react";

import { fmt, type Messages } from "../../../shared/i18n";
import { formatCssFontFamily } from "../../../shared/lyricRender";

export interface FontSizeControlProps {
  label?: string;
  value: number;
  min: number;
  max: number;
  unit?: string;
  inline?: boolean;
  inputTitle?: string;
  onCommit: (next: number) => void;
}

export function FontSizeControl({
  label,
  value,
  min,
  max,
  unit = "px",
  inline = false,
  inputTitle,
  onCommit,
}: FontSizeControlProps) {
  const [draft, setDraft] = useState(String(value));

  useEffect(() => {
    setDraft(String(value));
  }, [value]);

  const cancel = useRef(false);
  const commitDraft = () => {
    if (cancel.current) {
      cancel.current = false;
      return;
    }
    const parsed = Math.round(Number(draft));
    if (!Number.isFinite(parsed) || draft.trim() === "") {
      setDraft(String(value));
      return;
    }
    const clamped = Math.max(min, Math.min(max, parsed));
    setDraft(String(clamped));
    if (clamped !== value) {
      onCommit(clamped);
    }
  };

  const numBox = (
    <div className="size-input-wrap">
      <input
        type="number"
        className="size-num-input"
        min={min}
        max={max}
        value={draft}
        title={inputTitle ?? `${min}~${max}`}
        onChange={(e) => setDraft(e.target.value)}
        onKeyDown={(e) => {
          if (e.nativeEvent.isComposing || e.keyCode === 229) return;
          if (e.key === "Enter") {
            e.preventDefault();
            (e.currentTarget as HTMLInputElement).blur();
          } else if (e.key === "Escape") {
            e.preventDefault();
            cancel.current = true;
            setDraft(String(value));
            (e.currentTarget as HTMLInputElement).blur();
          }
        }}
        onBlur={commitDraft}
      />
      <span className="size-unit">{unit}</span>
    </div>
  );

  if (inline) {
    return (
      <div className="inline-size-ctrl">
        <input
          type="range"
          min={min}
          max={max}
          value={value}
          onChange={(e) => onCommit(Number(e.target.value))}
        />
        {numBox}
      </div>
    );
  }

  return (
    <div className="field">
      <div className="size-field-head">
        {label && <label>{label}</label>}
        {numBox}
      </div>
      <input
        type="range"
        min={min}
        max={max}
        value={value}
        onChange={(e) => onCommit(Number(e.target.value))}
      />
    </div>
  );
}

export function ToggleSwitch({
  label,
  checked,
  onChange,
}: {
  label?: string;
  checked: boolean;
  onChange: (v: boolean) => void;
}) {
  return (
    <label className="switch">
      <input
        type="checkbox"
        aria-label={label}
        checked={checked}
        onChange={(e) => onChange(e.target.checked)}
      />
      <span className="switch-track" />
    </label>
  );
}

export interface FontPickerProps {
  label?: string;
  value: string;
  fonts: string[];
  t: Messages;
  onChange: (next: string) => void;
}

export function FontPicker({
  label,
  value,
  fonts,
  t,
  onChange,
}: FontPickerProps) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const wrapRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!open) return;
    const onDocClick = (e: MouseEvent) => {
      if (wrapRef.current && !wrapRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    document.addEventListener("mousedown", onDocClick);
    return () => document.removeEventListener("mousedown", onDocClick);
  }, [open]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return fonts;
    return fonts.filter((f) => f.toLowerCase().includes(q));
  }, [fonts, query]);

  const primaryDisplay =
    value.split(",")[0].replace(/^['"]|['"]$/g, "").trim() || value;

  return (
    <div className="field font-picker" ref={wrapRef}>
      {label && <label>{label}</label>}
      <button
        type="button"
        className={`font-picker-trigger ${open ? "open" : ""}`}
        onClick={() => {
          setOpen((prev) => !prev);
          setQuery("");
        }}
      >
        <span
          className="font-picker-val"
          style={{ fontFamily: formatCssFontFamily(value) }}
        >
          {primaryDisplay}
        </span>
        <span style={{ fontSize: 10, color: "var(--muted)" }}>▼</span>
      </button>

      {open && (
        <div className="font-picker-popover">
          <input
            className="input"
            autoFocus
            placeholder={fmt(t.fontSearchPlaceholder, { count: fonts.length })}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.nativeEvent.isComposing || e.keyCode === 229) return;
              if (e.key === "Enter" && query.trim()) {
                const pick = filtered[0] ?? query.trim();
                onChange(pick);
                setOpen(false);
              } else if (e.key === "Escape") {
                setOpen(false);
              }
            }}
          />
          <div className="font-picker-list">
            {filtered.length === 0 ? (
              <button
                type="button"
                className="font-picker-option"
                onClick={() => {
                  if (query.trim()) onChange(query.trim());
                  setOpen(false);
                }}
              >
                {fmt(t.fontCustomApply, { query })}
              </button>
            ) : (
              filtered.map((f) => {
                const selected = primaryDisplay.toLowerCase() === f.toLowerCase();
                return (
                  <button
                    key={f}
                    type="button"
                    className={`font-picker-option ${selected ? "selected" : ""}`}
                    onClick={() => {
                      onChange(f);
                      setOpen(false);
                    }}
                  >
                    <span style={{ fontFamily: formatCssFontFamily(f) }}>{f}</span>
                    <span
                      style={{
                        fontFamily: formatCssFontFamily(f),
                        fontSize: 12,
                        color: "var(--muted)",
                      }}
                    >
                      {t.fontPreviewSample}
                    </span>
                  </button>
                );
              })
            )}
          </div>
        </div>
      )}
    </div>
  );
}
