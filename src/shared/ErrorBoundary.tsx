import React from "react";

interface Props {
  children: React.ReactNode;
  compact?: boolean;
}

interface State {
  error: Error | null;
}

export class ErrorBoundary extends React.Component<Props, State> {
  state: State = { error: null };

  static getDerivedStateFromError(error: Error): State {
    return { error };
  }

  componentDidCatch(error: Error, info: React.ErrorInfo) {
    console.error("LrcStudio render error:", error, info.componentStack);
  }

  render() {
    if (!this.state.error) return this.props.children;
    return (
      <div
        role="alert"
        style={{
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          gap: 10,
          width: "100%",
          height: "100%",
          minHeight: this.props.compact ? 80 : 240,
          padding: this.props.compact ? 12 : 24,
          color: "#f4f6fb",
          background: this.props.compact ? "rgba(10, 14, 24, 0.85)" : "#0d111a",
          fontFamily: "system-ui, sans-serif",
          textAlign: "center",
          boxSizing: "border-box",
        }}
      >
        <div style={{ fontSize: this.props.compact ? 13 : 15, fontWeight: 600 }}>
          LrcStudio encountered a rendering error
        </div>
        {!this.props.compact && (
          <div style={{ fontSize: 12, opacity: 0.75, maxWidth: 460, wordBreak: "break-word" }}>
            {this.state.error.message}
          </div>
        )}
        <button
          type="button"
          onClick={() => window.location.reload()}
          style={{
            padding: "6px 14px",
            borderRadius: 6,
            border: "1px solid rgba(255,255,255,0.22)",
            background: "rgba(255,255,255,0.12)",
            color: "#fff",
            cursor: "pointer",
            fontSize: 12,
          }}
        >
          Reload
        </button>
      </div>
    );
  }
}
