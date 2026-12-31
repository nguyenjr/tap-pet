import { invoke } from "@tauri-apps/api/core";

export function App() {
  const handleOpenLogs = () => {
    void invoke("open_logs_folder").catch((err) => {
      console.error("Failed to open logs folder:", err);
    });
  };

  return (
    <main style={{ fontFamily: "system-ui, sans-serif", padding: "1.5rem" }}>
      <h1>Tap Pet — Settings &amp; Stats</h1>
      <p>Settings and activity analytics will be wired in upcoming slices.</p>
      <div style={{ marginTop: "1rem" }}>
        <button type="button" onClick={handleOpenLogs}>
          Open Logs Folder
        </button>
      </div>
    </main>
  );
}
