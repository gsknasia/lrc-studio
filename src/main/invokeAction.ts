import { invoke } from "@tauri-apps/api/core";

// Fire-and-forget actions still surface backend errors in the editor toast.
export function invokeAction(command: string, args?: Record<string, unknown>) {
  return invoke(command, args).catch(error => {
    window.dispatchEvent(new CustomEvent("studio-action-failed", { detail: String(error) }));
  });
}
