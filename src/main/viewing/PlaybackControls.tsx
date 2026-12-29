import { invoke } from "@tauri-apps/api/core";
import { Pause, Play, SkipBack, SkipForward } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";
import type { Messages } from "../../shared/i18n";
import type { PlayerSnapshot } from "../../shared/types";

type Action = "previous" | "play" | "pause" | "next";

export function PlaybackControls({ player, t, showToast }: {
  player: PlayerSnapshot | null;
  t: Messages;
  showToast: (message: string) => void;
}) {
  const appId = player?.connected ? player.app_id : "";
  const [busy, setBusy] = useState(false);
  const inFlight = useRef(false);
  const revision = useRef(0);
  useLayoutEffect(() => {
    inFlight.current = false;
    setBusy(false);
    return () => { revision.current++; };
  }, [appId]);

  const send = async (action: Action) => {
    if (!appId || inFlight.current) return;
    inFlight.current = true;
    const id = ++revision.current;
    setBusy(true);
    const ok = await invoke<boolean>("control_playback", { appId, action }).catch(() => false);
    if (id !== revision.current) return;
    inFlight.current = false;
    setBusy(false);
    if (!ok) showToast(t.transportFailed);
  };
  const playing = player?.is_playing;
  const buttons = [
    ["previous", t.transportPrevious, SkipBack],
    playing ? ["pause", t.transportPause, Pause] as const : ["play", t.transportPlay, Play] as const,
    ["next", t.transportNext, SkipForward],
  ] as const;

  return (
    <div className="vm-transport">
      {buttons.map(([action, label, Icon], i) => (
        <button key={i} type="button" title={label} aria-label={label}
          disabled={!appId || busy} onClick={() => void send(action)}>
          <Icon size={i === 1 ? 26 : 20} fill="currentColor" aria-hidden />
        </button>
      ))}
    </div>
  );
}
