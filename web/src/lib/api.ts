import type {
  Artifact,
  AuthMe,
  AuthSignInResponse,
  ActiveWeb,
  BrowserEngineStatus,
  BrowserSession,
  BrowserText,
  EngineStatus,
  ExecutionMode,
  Health,
  ModeId,
  ProviderKey,
  ProjectsResponse,
  RunFile,
  RunFinalizeResult,
  RunJob,
  RunRuntime,
  RunSnapshot,
  RoutingStrategy,
  SkillSearch,
  MemoryFact,
  SubscriptionStatus,
  UpdateApplyResponse,
  UpdateChannel,
  UpdateCheck,
  VerifySubscriptionResponse,
  VoiceSessionResponse,
} from "../../shared/types";
import { engineUrl } from "./engine";

export class AxoApiError extends Error {
  status: number;
  /** Machine-readable reason from the engine, e.g. `DEVICE_LIMIT_REACHED`. */
  code: string;
  constructor(message: string, status: number, code = "") {
    super(message);
    this.name = "AxoApiError";
    this.status = status;
    this.code = code;
  }
}

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  let response: Response;
  try {
    response = await fetch(engineUrl(path), init);
  } catch {
    throw new AxoApiError("Axo engine is unreachable", 0);
  }
  if (!response.ok) {
    const detail = await response.text().catch(() => "");
    // Handlers answer `{ "error": "..." }`; show the message, not the envelope.
    let message = detail.trim();
    let code = "";
    try {
      const parsed = JSON.parse(message) as { error?: string; code?: string };
      if (parsed?.error) message = parsed.error;
      if (parsed?.code) code = parsed.code;
    } catch {
      /* plain text body */
    }
    const gateway = response.status >= 500 || response.status === 404;
    const error = new AxoApiError(
      message.slice(0, 240) ||
        (gateway
          ? "AXO AGENT engine is unreachable. Start it with ./dev-all.sh."
          : `Request failed with status ${response.status}`),
      response.status,
    );
    error.code = code;
    throw error;
  }
  return (await response.json()) as T;
}

const post = (body: unknown): RequestInit => ({
  method: "POST",
  headers: { "content-type": "application/json" },
  body: JSON.stringify(body),
});

export type ChatRequest = {
  session_id: string;
  mode: ModeId;
  execution: ExecutionMode;
  strategy: RoutingStrategy;
  messages: Array<{ role: "user" | "assistant" | "system"; content: string }>;
  council?: boolean;
  preferred_model?: string;
};

export type GatewayView = {
  telegram: {
    enabled: boolean;
    allow: string[];
    api_base: string;
    token_set: boolean;
    token_hint: string;
    polling: boolean;
  };
  whatsapp: {
    enabled: boolean;
    allow: string[];
    phone_number_id: string;
    verify_token_set: boolean;
    access_token_set: boolean;
    access_token_hint: string;
  };
  webhook_path: string;
};

export type GatewayPatch = {
  telegram: { enabled: boolean; token: string; allow: string[] };
  whatsapp: {
    enabled: boolean;
    verify_token: string;
    access_token: string;
    phone_number_id: string;
    allow: string[];
  };
};

export const api = {
  gateway: () => request<GatewayView>("/api/gateway"),
  saveGateway: (body: GatewayPatch) => request<{ ok: boolean }>("/api/gateway", post(body)),
  health: () => request<Health>("/health"),
  engineStatus: () => request<EngineStatus>("/api/freellmapi/status"),
  keys: () => request<{ keys: ProviderKey[] }>("/api/freellmapi/keys"),
  addKey: (platform: string, key: string, label = "", baseUrl = "", modelId = "") =>
    request<{ key: ProviderKey }>(
      "/api/freellmapi/keys",
      post({ platform, key, label, base_url: baseUrl, model_id: modelId }),
    ),
  removeKey: (id: number) =>
    request<{ removed: boolean }>(`/api/freellmapi/keys/${id}`, { method: "DELETE" }),
  setEngine: (mode: "zero-setup" | "full", strategy: RoutingStrategy) =>
    request<{ mode: string; strategy: string }>(
      "/api/freellmapi/config",
      post({ mode, strategy }),
    ),
  setExecution: (execution: ExecutionMode) =>
    request<{ execution: ExecutionMode }>("/api/settings", post({ execution })),
  skills: (query: string, limit = 8) =>
    request<SkillSearch>(
      `/api/skills?q=${encodeURIComponent(query)}&limit=${limit}`,
    ),
  projects: () => request<ProjectsResponse>("/api/projects"),
  createTemplate: (name: string, template: string) =>
    request<{ name: string; template: string; files: number }>(
      "/api/projects/template",
      post({ name, template }),
    ),
  runRuntime: () => request<RunRuntime>("/api/run/runtime"),
  terminalExec: (command: string, cwd?: string) =>
    request<{ exitCode: number | null; stdout: string; stderr: string }>(
      "/api/terminal/exec",
      post({ command, cwd }),
    ),
  runPrepare: (project: string) =>
    request<RunSnapshot>("/api/run/prepare", post({ project })),
  runNative: (run_id: string, entry: string) =>
    request<RunJob>("/api/run/native", post({ run_id, entry })),
  runStatus: (run_id: string) =>
    request<RunJob>(`/api/run/native/${encodeURIComponent(run_id)}`),
  runStop: (run_id: string) =>
    request<RunJob>(`/api/run/native/${encodeURIComponent(run_id)}/stop`, post({})),
  runFinalize: (run_id: string, action: "save" | "discard", files?: RunFile[]) =>
    request<RunFinalizeResult>("/api/run/finalize", post({ run_id, action, files })),
  openProject: (name: string) =>
    request<{ name: string; files: ProjectsResponse["projects"][number]["files"] }>(
      `/api/projects/${encodeURIComponent(name)}`,
    ),
  quickAction: (action: string, text: string) =>
    request<{ action: string; result: string; saved?: boolean }>(
      "/api/companion/quick",
      post({ action, text }),
    ),
  memory: (query = "") =>
    request<{ facts: MemoryFact[]; count: number }>(
      `/api/memory${query.trim() ? `?q=${encodeURIComponent(query.trim())}` : ""}`,
    ),
  addMemory: (body: string, kind = "fact") =>
    request<{ fact: MemoryFact }>("/api/memory", post({ body, kind })),
  updateMemory: (id: string, body: string) =>
    request<{ fact: MemoryFact }>(
      `/api/memory/${encodeURIComponent(id)}`,
      { ...post({ body }), method: "PATCH" },
    ),
  deleteMemory: (id: string) =>
    request<{ ok: boolean }>(`/api/memory/${encodeURIComponent(id)}`, { method: "DELETE" }),
  fileText: (path: string) =>
    request<{ path: string; content: string }>(
      `/api/files?path=${encodeURIComponent(path)}`,
    ),
  fileUrl: (path: string) =>
    engineUrl(`/api/files/manifest?path=${encodeURIComponent(path)}`),
  downloadFileUrl: (path: string) =>
    engineUrl(`/api/files/download?path=${encodeURIComponent(path)}`),
  exportFileUrl: (path: string, format: "docx" | "pdf") =>
    engineUrl(`/api/files/export?path=${encodeURIComponent(path)}&format=${format}`),
  zipUrl: (name: string) =>
    engineUrl(`/api/files/zip?project=${encodeURIComponent(name)}`),
  browserStatus: () => request<BrowserEngineStatus>("/api/browser/status"),
  browserOpen: (url: string) =>
    request<BrowserSession>("/api/browser/open", post({ url })),
  browserFrame: (id: string, width: number, height: number) =>
    request<BrowserSession>(
      `/api/browser/frame?id=${encodeURIComponent(id)}&width=${width}&height=${height}`,
    ),
  browserInteract: (
    id: string,
    payload: {
      action: "click" | "type" | "key" | "scroll" | "navigate";
      x?: number;
      y?: number;
      text?: string;
      url?: string;
      deltaY?: number;
      key?: string;
    },
  ) => request<BrowserSession>("/api/browser/interact", post({ id, ...payload })),
  browserHistory: (id: string, direction: "back" | "forward") =>
    request<BrowserSession>("/api/browser/interact", post({ id, action: direction })),
  browserText: (id: string) =>
    request<BrowserText>(`/api/browser/text?id=${encodeURIComponent(id)}`),
  browserFetch: (url: string) =>
    request<BrowserText>(`/api/browser/fetch?url=${encodeURIComponent(url)}`),
  browserClose: (id: string) =>
    request<{ closed: boolean }>("/api/browser/close", post({ id })),
  approve: (id: string, approve: boolean) =>
    request<{ status: string; path?: string; artifact?: Artifact }>(
      `/api/approvals/${encodeURIComponent(id)}`,
      post({ approve }),
    ),
  screenshot: (path: string) =>
    request<{ path: string; frame: string }>(
      `/api/verifier/screenshot?path=${encodeURIComponent(path)}`,
    ),
  voiceStatus: (pipecatUrl?: string) =>
    request<{ pipecat_url: string; pipecat_online: boolean; mode: string; fallback: string }>(
      `/api/voice/status${pipecatUrl ? `?pipecat_url=${encodeURIComponent(pipecatUrl)}` : ""}`,
    ),
  voiceOpening: (body: {
    direction: "outgoing" | "incoming";
    reason?: string;
    title?: string;
    language?: "id" | "en";
  }) =>
    request<{ ok: boolean; opening: string; direction: string; source: string; facts_used: number }>(
      "/api/voice/opening",
      post(body),
    ),
  triggerIncoming: (reason: string, title: string) =>
    request<{ triggered: boolean }>(
      "/api/voice/trigger-incoming",
      post({ reason, title }),
    ),
  authMe: () => request<AuthMe>("/api/auth/me"),
  authRegister: (name: string, email: string, password: string) =>
    request<AuthSignInResponse>(
      "/api/auth/register",
      post({ name, email, password }),
    ),
  authLogin: (email: string, password: string, replaceOldestDevice = false) =>
    request<AuthSignInResponse>(
      "/api/auth/login",
      post({ email, password, replace_oldest_device: replaceOldestDevice }),
    ),
  authLogout: () => request<{ ok: boolean }>("/api/auth/logout", post({})),
  subscriptionStatus: () => request<SubscriptionStatus>("/api/subscription/status"),
  verifyTrakteer: (orderIdOrEmail: string) =>
    request<VerifySubscriptionResponse>(
      "/api/subscription/verify-trakteer",
      post({ order_id_or_email: orderIdOrEmail }),
    ),
  voiceSession: () =>
    request<VoiceSessionResponse>("/api/voice/session", { method: "POST" }),
  updateCheck: (channel: UpdateChannel) =>
    request<UpdateCheck>(`/api/updater/check?channel=${channel}`),
  updateApply: (channel: UpdateChannel) =>
    request<UpdateApplyResponse>("/api/updater/apply", post({ channel })),
  updaterActive: () => request<ActiveWeb>("/api/updater/active"),
  reviseSection: (body: {
    path: string;
    page_title: string;
    section_id: string;
    section_html: string;
    instruction: string;
  }) =>
    request<{ ok: boolean; section_html: string }>("/api/canvas/revise", post(body)),
  openChat: (body: ChatRequest, signal: AbortSignal) =>
    fetch(engineUrl("/v1/chat"), { ...post(body), signal }),

  // Hermes surfaces: skills, memory files, workspace, cron, toolsets.
  skillsList: () => request<{ skills: SkillInfo[]; count: number; dir: string }>("/api/skills"),
  skill: (name: string) =>
    request<{ name: string; content: string }>(`/api/skills/${encodeURIComponent(name)}`),
  saveSkill: (name: string, content: string) =>
    request<{ name: string; bytes: number }>(`/api/skills/${encodeURIComponent(name)}`, {
      ...post({ content }),
      method: "PUT",
    }),
  createSkill: (name: string, content = "") =>
    request<{ name: string; bytes: number }>("/api/skills", post({ name, content })),
  deleteSkill: (name: string) =>
    request<{ removed: string }>(`/api/skills/${encodeURIComponent(name)}`, { method: "DELETE" }),
  installSkill: (url: string, name = "") =>
    request<{ name: string; bytes: number }>("/api/skills/install", post({ url, name })),
  memoryFile: (target: "memory" | "user") =>
    request<MemoryFile>(`/api/memory/file?target=${target}`),
  saveMemoryFile: (target: "memory" | "user", content: string) =>
    request<{ bytes: number }>("/api/memory/file", { ...post({ target, content }), method: "PUT" }),
  workspace: (path = "") =>
    request<WorkspaceListing>(`/api/workspace?path=${encodeURIComponent(path)}`),
  workspaceFile: (path: string) =>
    request<WorkspaceFile>(`/api/workspace/file?path=${encodeURIComponent(path)}`),
  preview: () => request<PreviewListing>("/api/preview"),
  tools: () => request<{ count: number; tools: ToolInfo[] }>("/api/tools"),
  engine: () => request<EngineInfo>("/api/engine"),
  providerModels: (base_url: string, api_key: string) =>
    request<{ models: string[] }>("/api/provider/models", post({ base_url, api_key })),
  openrouterExchange: (code: string, code_verifier: string) =>
    request<{ api_key: string }>(
      "/api/provider/openrouter/exchange",
      post({ code, code_verifier }),
    ),
  applyEngine: (body: { model?: string; api_key?: string; base_url?: string }) =>
    request<{ provider: string; model: string }>("/api/engine", post(body)),
  cron: () => request<{ jobs: CronJob[]; running: CronTask[]; now: number }>("/api/cron"),
  createCron: (body: { name: string; prompt: string; every_minutes: number }) =>
    request<{ job: CronJob }>("/api/cron", post(body)),
  toggleCron: (id: string, enabled: boolean) =>
    request<{ job: CronJob }>(`/api/cron/${encodeURIComponent(id)}`, {
      ...post({ enabled }),
      method: "PATCH",
    }),
  deleteCron: (id: string) =>
    request<{ removed: boolean }>(`/api/cron/${encodeURIComponent(id)}`, { method: "DELETE" }),
  runCron: (id: string) =>
    request<{ started: string }>(`/api/cron/${encodeURIComponent(id)}/run`, { method: "POST" }),
  runtime: () => request<RuntimeStatus>("/api/runtime"),
  setRuntimeMode: (mode: "standard" | "isolated") =>
    request<RuntimeStatus>("/api/runtime", post({ mode })),
  installRuntime: () => request<RuntimeStatus>("/api/runtime/install", post({})),
  resetRuntime: () => request<RuntimeStatus>("/api/runtime/reset", post({})),
};

export type RuntimeProgress = { phase: string; percent: number; message: string };

export type RuntimeStatus = {
  mode: "standard" | "isolated";
  installed: boolean;
  rootfs_bytes: number;
  proot: string | null;
  busy: boolean;
  progress: RuntimeProgress | null;
  rootfs: string;
  url: string;
};

export type SkillInfo = {
  name: string;
  description: string;
  category: string | null;
  bytes: number;
  path: string;
};

export type MemoryFile = {
  target: "memory" | "user";
  file: string;
  content: string;
  bytes: number;
  limit: number;
  path: string;
};

export type WorkspaceEntry = {
  name: string;
  path: string;
  dir: boolean;
  size: number;
  modified: number;
  kind: string;
};

export type WorkspaceListing = { path: string; root: string; entries: WorkspaceEntry[] };

export type WorkspaceFile = { path: string; content: string; kind: string; binary: boolean };

export type PreviewFile = {
  path: string;
  name: string;
  kind: "page" | "markdown";
  size: number;
  modified: number;
};

export type PreviewListing = { root: string; files: PreviewFile[] };

export type ToolInfo = { name: string; description: string; parameters: unknown };

export type EngineInfo = {
  provider: "axollm" | "byok";
  label: string;
  model: string;
  pinned: string | null;
  models: Array<{ model: string; label: string }>;
  tools: number;
  zero_setup: boolean;
  workspace: string;
  home: string;
  version: string;
};

export type CronJob = {
  id: string;
  name: string;
  prompt: string;
  every_minutes: number;
  enabled: boolean;
  created_at: number;
  next_run: number;
  last_run: number | null;
  last_status: string | null;
  last_output: string | null;
  runs: number;
};

export type CronTask = { id: string; name: string; started_at: number; session: string };
