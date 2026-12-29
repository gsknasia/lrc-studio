import React, { useEffect } from "react";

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
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !e.isComposing && e.keyCode !== 229) {
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [onClose]);

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal" onClick={(e) => e.stopPropagation()}>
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
            autoFocus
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
