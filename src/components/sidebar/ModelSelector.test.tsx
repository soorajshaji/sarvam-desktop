import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { MOCK_MODELS } from "../../test/fixtures";
import { ModelSelector } from "./ModelSelector";

async function open(modelId: string, models = MOCK_MODELS) {
  const onModelChange = vi.fn();
  const onReasoningChange = vi.fn();
  render(<ModelSelector models={models} model={modelId} reasoning="default" onModelChange={onModelChange} onReasoningChange={onReasoningChange} />);
  await userEvent.click(screen.getByRole("button", { name: "Model and reasoning" }));
  return { onModelChange, onReasoningChange };
}

function efforts(): string[] | null {
  const g = screen.queryByRole("group", { name: "Reasoning" });
  return g ? within(g).getAllByRole("menuitemradio").map((b) => b.getAttribute("data-value")!) : null;
}

describe("ModelSelector reasoning options", () => {
  it("sarvam-105b: all efforts plus Off (none folded into Off)", async () => {
    await open("sarvam-105b");
    expect(efforts()).toEqual(["default", "low", "medium", "high", "max", "off"]);
  });

  it("sarvam-105b-conversations: hidden (reasoning null)", async () => {
    await open("sarvam-105b-conversations");
    expect(efforts()).toBeNull();
  });

  it("glm5.3: low/high/max, no Off because it cannot be disabled", async () => {
    await open("glm5.3");
    expect(efforts()).toEqual(["default", "low", "high", "max"]);
  });

  it("gemma4: hidden (reasoning null)", async () => {
    await open("gemma4");
    expect(efforts()).toBeNull();
  });

  it("long model lists scroll inside the menu while reasoning stays visible", async () => {
    const many = Array.from({ length: 30 }, (_, i) => ({ ...MOCK_MODELS[0], id: `m${i}`, displayName: `Model ${i}` }));
    await open("m0", many);
    const menu = screen.getByRole("menu", { name: "Models" });
    const list = within(menu).getByTestId("model-list");
    expect(list.className).toContain("overflow-y-auto");
    expect(menu.className).toMatch(/max-h-/);
    expect(within(list).getAllByRole("menuitemradio")).toHaveLength(30);
    // Reasoning options are outside the scrolling list.
    const group = within(menu).getByRole("group", { name: "Reasoning" });
    expect(list.contains(group)).toBe(false);
  });

  it("lists only chat models that support tools and reports picks", async () => {
    const models = [
      ...MOCK_MODELS,
      { ...MOCK_MODELS[3], id: "no-tools", displayName: "No Tools", supportsTools: false },
      { ...MOCK_MODELS[3], id: "embed", displayName: "Embed", kind: "embedding" },
    ];
    const { onModelChange, onReasoningChange } = await open("sarvam-105b", models);
    const menu = screen.getByRole("menu", { name: "Models" });
    const names = within(menu)
      .getAllByRole("menuitemradio")
      .filter((b) => !b.getAttribute("data-value"))
      .map((b) => b.querySelector("span span")?.textContent);
    expect(names).toEqual(["Sarvam 105B", "Sarvam 105B Conversations", "GLM 5.3", "Gemma 4 31B"]);
    await userEvent.click(within(menu).getByRole("menuitemradio", { name: /GLM 5\.3/ }));
    expect(onModelChange).toHaveBeenCalledWith("glm5.3");
    await userEvent.click(within(menu).getByRole("menuitemradio", { name: "High" }));
    expect(onReasoningChange).toHaveBeenCalledWith("high");
  });
});
