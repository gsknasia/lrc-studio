import React, { useEffect, useRef, useLayoutEffect } from "react";

import { fmt, type Messages } from "../../shared/i18n";
import type { EditingRubyState } from "./LyricsTab";

interface RubyEditModalProps {
  editingRuby: EditingRubyState;
  onChange: (next: EditingRubyState) => void;
  onClose: () => void;
  onSave: () => void;
  t: Messages;
}

export const RubyEditModal: React.FC<RubyEditModalProps> = ({
  editingRuby,
  onChange,
  onClose,
  onSave,
  t,
}) => {
  const modalRef = useRef<HTMLDivElement | null>(null);
  const backdropDown = useRef(false);
  useLayoutEffect(() => {
    const previous = document.activeElement as HTMLElement | null;
    modalRef.current?.querySelector<HTMLInputElement>(".input")?.focus();
    return () => { if (previous?.isConnected) previous.focus(); };
  }, []);
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Tab" && modalRef.current) {
        const focusable = Array.from(modalRef.current.querySelectorAll<HTMLElement>("button:not(:disabled),input:not(:disabled)"));
        const first = focusable[0], last = focusable[focusable.length - 1];
        const active = document.activeElement;
        if (!active || !focusable.includes(active as HTMLElement)) {
          e.preventDefault();
          (e.shiftKey ? last : first)?.focus();
        } else if (e.shiftKey && active === first) { e.preventDefault(); last?.focus(); }
        else if (!e.shiftKey && active === last) { e.preventDefault(); first?.focus(); }
      }
      if (e.key === "Escape" && !e.isComposing && e.keyCode !== 229) {
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [onClose]);

  return (
    <div className="modal-backdrop"
      onMouseDown={e => { backdropDown.current = e.target === e.currentTarget; }}
      onClick={e => { if (backdropDown.current && e.target === e.currentTarget) onClose(); backdropDown.current = false; }}>
      <div className="modal" role="dialog" aria-modal="true" aria-label={t.rubyModalTitle} ref={modalRef} onClick={(e) => e.stopPropagation()}>
        <h3 style={{ fontSize: 15 }}>{t.rubyModalTitle}</h3>
        <div style={{ fontSize: 13, color: "var(--muted)" }}>
          {t.rubyModalBase}
          <strong style={{ color: "var(--text)", fontSize: 18 }}>
            {editingRuby.ruby.base}
          </strong>
          <span style={{ marginLeft: 8 }}>
            {fmt(t.rubyModalRange, {
              start: editingRuby.ruby.char_start,
              end: editingRuby.ruby.char_end,
            })}
          </span>
        </div>
        <div className="field">
          <label>{t.rubyModalInputLabel}</label>
          <input
            className="input"
            value={editingRuby.newReading}
            onChange={(e) =>
              onChange({ ...editingRuby, newReading: e.target.value })
            }
            onKeyDown={(e) => !e.nativeEvent.isComposing && e.keyCode !== 229 && e.key === "Enter" && onSave()}
          />
        </div>
        <label
          style={{ display: "flex", alignItems: "center", gap: 8, fontSize: 12 }}
        >
          <input
            type="checkbox"
            checked={editingRuby.saveGlobal}
            onChange={(e) =>
              onChange({ ...editingRuby, saveGlobal: e.target.checked })
            }
          />
          {t.rubyModalGlobalCheck} (<code>custom_readings.toml</code>)
        </label>
        <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
          <button className="btn" onClick={onClose}>
            {t.cancel}
          </button>
          <button className="btn primary" onClick={onSave}>
            {t.rubyModalSave}
          </button>
        </div>
      </div>
    </div>
  );
};
