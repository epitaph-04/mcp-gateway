export default function TabBar(props: { active: string; onChange: (tab: string) => void }) {
  const tabs = [
    { id: "overview", label: "Overview" },
    { id: "search", label: "Search" },
    { id: "tools", label: "Tools" },
    { id: "analytics", label: "Analytics" },
    { id: "logs", label: "Logs" },
    { id: "health", label: "Health" },
    { id: "sessions", label: "Sessions" },
    { id: "config", label: "Config" },
  ];

  return (
    <div class="tab-bar">
      {tabs.map((tab) => (
        <button
          class={`tab-btn${props.active === tab.id ? " active" : ""}`}
          onClick={() => props.onChange(tab.id)}
        >
          {tab.label}
        </button>
      ))}
    </div>
  );
}
