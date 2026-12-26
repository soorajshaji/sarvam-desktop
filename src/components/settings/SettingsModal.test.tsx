import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { api as realApi } from "../../lib/api";
import { DEFAULT_SETTINGS, type AppSettings, type PluginsOverview } from "../../types/ipc";
import { ApiKeySection } from "./ApiKeySection";
import { AppearanceSection } from "./AppearanceSection";
import { splitArgs } from "./ConnectorsSection";
import { PluginsSection } from "./PluginsSection";
import { SettingsModal } from "./SettingsModal";
import { SkillsSection } from "./SkillsSection";

function fakeApi(over: Partial<typeof realApi> = {}): typeof realApi {
  const base = Object.fromEntries(Object.keys(realApi).map((k) => [k, vi.fn().mockResolvedValue(undefined)])) as unknown as typeof realApi;
  return { ...base, ...over };
}

describe("ApiKeySection", () => {
  it("shows the auth error for a rejected key", async () => {
    const api = { saveApiKey: vi.fn().mockRejectedValue({ kind: "auth", message: "Sarvam rejected this API key (403)." }), deleteApiKey: vi.fn() };
    const onKeyChanged = vi.fn();
    render(<ApiKeySection status={{ hasKey: false, source: "none" }} api={api} onKeyChanged={onKeyChanged} />);
    expect(screen.getByTestId("key-status")).toHaveTextContent("No API key configured");
    await userEvent.type(screen.getByLabelText("API key"), "bad");
    await userEvent.click(screen.getByRole("button", { name: "Save" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Invalid API key");
    expect(onKeyChanged).not.toHaveBeenCalled();
  });

  it("saves a key and never displays it", async () => {
    const api = { saveApiKey: vi.fn().mockResolvedValue({ hasKey: true, source: "keychain" }), deleteApiKey: vi.fn() };
    const onKeyChanged = vi.fn();
    render(<ApiKeySection status={{ hasKey: false, source: "none" }} api={api} onKeyChanged={onKeyChanged} />);
    const input = screen.getByLabelText("API key");
    expect(input).toHaveAttribute("type", "password");
    await userEvent.type(input, "dev");
    await userEvent.click(screen.getByRole("button", { name: "Save" }));
    expect(await screen.findByText(/verified and saved/)).toBeInTheDocument();
    expect(api.saveApiKey).toHaveBeenCalledWith("dev");
    expect(onKeyChanged).toHaveBeenCalledWith({ hasKey: true, source: "keychain" });
    expect(input).toHaveValue("");
  });
});

describe("SettingsModal", () => {
  const props = (over: Partial<Parameters<typeof SettingsModal>[0]> = {}) => ({
    open: true,
    section: "profile" as const,
    onSection: vi.fn(),
    onClose: vi.fn(),
    api: fakeApi(),
    keyStatus: { hasKey: true, source: "keychain" as const },
    onKeyChanged: vi.fn(),
    settings: DEFAULT_SETTINGS,
    update: vi.fn(),
    models: [],
    onChatsChanged: vi.fn(),
    ...over,
  });

  it("lists sections, filters them by search, and switches", async () => {
    const p = props();
    render(<SettingsModal {...p} />);
    const nav = screen.getByRole("navigation", { name: "Settings sections" });
    const labels = within(nav).getAllByRole("button").map((b) => b.textContent);
    expect(labels).toEqual(["Profile", "Appearance", "Models", "API key", "Computer", "Connectors", "Plugins", "Skills", "Data"]);
    await userEvent.type(screen.getByLabelText("Search settings"), "mcp");
    expect(within(nav).getAllByRole("button").map((b) => b.textContent)).toEqual(["Connectors"]);
    await userEvent.click(within(nav).getByRole("button", { name: "Connectors" }));
    expect(p.onSection).toHaveBeenCalledWith("connectors");
  });

  it("cannot be closed without an API key", () => {
    render(<SettingsModal {...props({ keyStatus: { hasKey: false, source: "none" }, section: "api" })} />);
    expect(screen.getByRole("button", { name: "Close settings" })).toBeDisabled();
  });

  it("profile edits go through update", async () => {
    const update = vi.fn();
    render(<SettingsModal {...props({ update })} />);
    await userEvent.type(screen.getByLabelText("What should Sarvam call you?"), "S");
    const patch = update.mock.calls[0][0] as (s: AppSettings) => AppSettings;
    expect(patch(DEFAULT_SETTINGS).profile.nickname).toBe("S");
  });
});

describe("AppearanceSection", () => {
  it("changes theme, chat font and size", async () => {
    const update = vi.fn();
    render(<AppearanceSection settings={DEFAULT_SETTINGS} update={update} />);
    await userEvent.click(screen.getByRole("radio", { name: "Dark" }));
    await userEvent.click(screen.getByRole("radio", { name: /Serif/ }));
    await userEvent.click(screen.getByRole("radio", { name: "Large" }));
    const results = update.mock.calls.map(([f]) => (f as (s: AppSettings) => AppSettings)(DEFAULT_SETTINGS).appearance);
    expect(results.map((a) => [a.theme, a.chatFont, a.fontSize])).toEqual([
      ["dark", "sans", "default"],
      ["system", "serif", "default"],
      ["system", "sans", "large"],
    ]);
  });
});

describe("ConnectorsSection splitArgs", () => {
  it("honors quotes", () => {
    expect(splitArgs('npx -y server "C:/My Files" x')).toEqual(["npx", "-y", "server", "C:/My Files", "x"]);
  });
});

const OVERVIEW: PluginsOverview = {
  marketplaces: [
    {
      name: "test-market",
      source: "acme/plugins",
      description: "Test",
      owner: "Acme",
      lastUpdated: 0,
      error: null,
      plugins: [
        { name: "docs", description: "Docs tools", version: "1.0.0", author: "Acme", category: "productivity", sourceKind: "local", unsupported: null, installed: false },
        { name: "npmthing", description: null, version: null, author: null, category: null, sourceKind: "unsupported", unsupported: "'npm' sources are not supported yet", installed: false },
      ],
    },
  ],
  installed: [],
};

describe("PluginsSection", () => {
  it("discovers and installs a plugin; unsupported ones cannot be installed", async () => {
    const installed: PluginsOverview = {
      marketplaces: [{ ...OVERVIEW.marketplaces[0], plugins: [{ ...OVERVIEW.marketplaces[0].plugins[0], installed: true }, OVERVIEW.marketplaces[0].plugins[1]] }],
      installed: [
        {
          id: "docs@test-market",
          name: "docs",
          marketplace: "test-market",
          version: "1.0.0",
          description: "Docs tools",
          enabled: true,
          installPath: "x",
          installedAt: 0,
          components: { skills: ["summarize"], commands: ["brief"], agents: [], hooks: false, mcpServers: ["helper"] },
        },
      ],
    };
    const api = fakeApi({ listPlugins: vi.fn().mockResolvedValue(OVERVIEW), installPlugin: vi.fn().mockResolvedValue(installed) });
    render(<PluginsSection api={api} onOpenConnectors={vi.fn()} />);
    // No plugins installed yet: opens on Discover.
    const listings = await screen.findAllByTestId("plugin-listing");
    expect(listings).toHaveLength(2);
    expect(within(listings[1]).getByRole("button", { name: "Install" })).toBeDisabled();
    await userEvent.click(within(listings[0]).getByRole("button", { name: "Install" }));
    expect(api.installPlugin).toHaveBeenCalledWith("docs", "test-market");
    expect(await screen.findByText(/Installed docs/)).toBeInTheDocument();
    await userEvent.click(screen.getByRole("tab", { name: /Installed/ }));
    const card = screen.getByTestId("installed-plugin");
    expect(card).toHaveTextContent("1 skill");
    expect(card).toHaveTextContent("1 MCP server (off until enabled)");
    expect(card).toHaveTextContent("1 command: not run by Sarvam");
  });

  it("adds a marketplace from the input", async () => {
    const api = fakeApi({ listPlugins: vi.fn().mockResolvedValue({ marketplaces: [], installed: [] }), addMarketplace: vi.fn().mockResolvedValue(OVERVIEW) });
    render(<PluginsSection api={api} onOpenConnectors={vi.fn()} />);
    const input = await screen.findByLabelText("Marketplace source");
    await userEvent.type(input, "acme/plugins");
    await userEvent.click(screen.getByRole("button", { name: "Add" }));
    expect(api.addMarketplace).toHaveBeenCalledWith("acme/plugins");
    expect(await screen.findAllByTestId("plugin-listing")).toHaveLength(2);
  });
});

describe("SkillsSection", () => {
  it("groups skills by source and toggles them", async () => {
    const skills = [
      { id: "notes", name: "notes", description: "Take notes", source: "user", dir: "a", enabled: true },
      { id: "docs:summarize", name: "summarize", description: "Summarize", source: "docs@test-market", dir: "b", enabled: true },
    ];
    const api = fakeApi({
      listSkills: vi.fn().mockResolvedValue(skills),
      setSkillEnabled: vi.fn().mockResolvedValue([skills[0], { ...skills[1], enabled: false }]),
    });
    render(<SkillsSection api={api} onOpenPlugins={vi.fn()} />);
    expect(await screen.findByText("Your skills")).toBeInTheDocument();
    expect(screen.getByText("From docs@test-market")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("switch", { name: "Enable summarize" }));
    expect(api.setSkillEnabled).toHaveBeenCalledWith("docs:summarize", false);
    expect(screen.getByRole("switch", { name: "Enable summarize" })).toHaveAttribute("aria-checked", "false");
  });
});
