import type { ModelInfo } from "../types/ipc";

/** The four models served by sarvam-mock (camelCase, as list_models returns them). */
export const MOCK_MODELS: ModelInfo[] = [
  {
    id: "sarvam-105b",
    displayName: "Sarvam 105B",
    supportsTools: true,
    contextLength: 131072,
    kind: "chat",
    status: "ga",
    endpoints: ["/v2/chat/completions"],
    reasoning: { canDisable: true, defaultOn: true, efforts: ["none", "low", "medium", "high", "max"], defaultEffort: "medium" },
    defaultMaxTokens: 8192,
  },
  {
    id: "sarvam-105b-conversations",
    displayName: "Sarvam 105B Conversations",
    supportsTools: true,
    contextLength: 32768,
    kind: "chat",
    status: "ga",
    endpoints: ["/v2/chat/completions"],
    reasoning: null,
    defaultMaxTokens: 4096,
  },
  {
    id: "glm5.3",
    displayName: "GLM 5.3",
    supportsTools: true,
    contextLength: 1048576,
    kind: "chat",
    status: "ga",
    endpoints: ["/v2/chat/completions", "/v2/responses"],
    reasoning: { canDisable: false, defaultOn: true, efforts: ["low", "high", "max"], defaultEffort: "max" },
    defaultMaxTokens: 32768,
  },
  {
    id: "gemma4",
    displayName: "Gemma 4 31B",
    supportsTools: true,
    contextLength: 262144,
    kind: "chat",
    status: "ga",
    endpoints: ["/v2/chat/completions", "/v2/responses"],
    reasoning: null,
    defaultMaxTokens: 8192,
  },
];
