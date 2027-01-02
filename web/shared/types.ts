export const MODE_IDS = [
  "chat",
  "document",
  "research",
  "coding",
  "slides",
  "spreadsheet",
  "planning",
  "review",
] as const;

export type ModeId = (typeof MODE_IDS)[number];

export type ToolEvent = {
  id: string;
  name: string;
  status: "running" | "done" | "failed";
  detail?: string;
  /** Raw JSON arguments of the call, newlines intact. */
  args?: string | null;
  /** Snippet of what the tool returned, once it finished. */
  result?: string | null;
  ms?: number;
};

export type ApprovalFile = {
  path: string;
  added: number;
  removed: number;
  preview: string;
};

export type ApprovalRequest = {
  id: string;
  title: string;
  summary: string;
  files: ApprovalFile[];
  status: "pending" | "approved" | "denied";
};

export type Artifact = {
  path: string;
  title: string;
  kind: "html" | "markdown" | "image" | "pdf" | "sheet" | "slides" | "file";
  frame?: string;
  clientRender?: boolean;
  url?: string;
};

export type MemoryFact = {
  id: string;
  body: string;
  kind: "preference" | "fact" | "person" | "goal" | string;
  source: string;
  session_id?: string | null;
  created_at: number;
  updated_at: number;
};

export type CouncilView = {
  role: "planner" | "critic" | "executor" | string;
  label: string;
  provider: string;
  model: string;
  text: string;
  ms?: number;
  error?: string;
};

export type ChatMessage = {
  id: string;
  sessionId: string;
  role: "user" | "assistant";
  content: string;
  mode: ModeId;
  createdAt: number;
  seq?: number;
  model?: string;
  provider?: string;
  tools?: ToolEvent[];
  approval?: ApprovalRequest;
  artifacts?: Artifact[];
  council?: CouncilView[];
  error?: string;
  streaming?: boolean;
};

export type Session = {
  id: string;
  title: string;
  mode: ModeId;
  createdAt: number;
  updatedAt: number;
  messageCount: number;
  preview: string;
};

export type Goal = {
  id: string;
  title: string;
  detail?: string;
  done: boolean;
  createdAt: number;
  updatedAt: number;
};

export type Health = {
  ok: boolean;
  version: string;
  uptime_ms: number;
  engine: { zero_setup: boolean; providers: number; models: number; strategy: string };
  skills: { entries: number; indexed: boolean };
  browser: { engine: string; sessions: number };
  workspace: { root: string };
};

export type EngineStatus = {
  mode: "zero-setup" | "full";
  strategy: RoutingStrategy;
  providers: Array<{
    id: string;
    label: string;
    keyless: boolean;
    keys: number;
    status: "ready" | "missing-key" | "cooling" | "unknown";
    models: number;
    monthly_token_budget: number;
  }>;
  models: number;
  usage: { tokens_used: number; monthly_token_budget: number; requests: number };
  routing: RoutingStrategy[];
};

export type RoutingStrategy = "balanced" | "smartest" | "fastest" | "reliable";

export type ModelRow = {
  id: number;
  platform: string;
  model_id: string;
  display_name: string;
  intelligence_rank: number;
  speed_rank: number;
  context_window: number | null;
  enabled: number;
  keyless: number;
  strategy_score?: number;
};

export type ProviderKey = {
  id: number;
  platform: string;
  label: string;
  status: string;
  enabled: number;
  created_at: string;
  last_checked_at: string | null;
};

export type SkillEntry = {
  id: number;
  name: string;
  source: string;
  category: string;
  summary: string;
  install?: string;
  url?: string;
};

export type SkillSearch = {
  total: number;
  took_ms: number;
  query: string;
  entries: SkillEntry[];
};

export type ProjectFile = {
  path: string;
  name: string;
  size: number;
  kind: "markdown" | "html" | "code" | "image" | "document" | "sheet" | "slides" | "other";
  modified: number;
};

export type Project = {
  name: string;
  files: ProjectFile[];
  updated: number;
};

export type ProjectsResponse = {
  root: string;
  projects: Project[];
  files: ProjectFile[];
};

export type RunRuntime = {
  platform: string;
  native: boolean;
  python: boolean;
  bun: boolean;
  webcontainer: boolean;
  timeout_secs: number;
};

export type RunFile = {
  path: string;
  content: string;
};

export type RunSnapshot = {
  run_id: string;
  project: string;
  files: RunFile[];
};

export type RunChangedFile = {
  path: string;
  status: "added" | "modified" | "deleted";
};

export type RunJobStatus = "running" | "done" | "failed" | "timeout" | "stopped";

export type RunJob = {
  run_id: string;
  status: RunJobStatus;
  engine: string;
  entry: string;
  exit_code: number | null;
  stdout: string;
  stderr: string;
  truncated: boolean;
  duration_ms: number;
  changed: RunChangedFile[];
};

export type RunFinalizeResult = {
  status: "saved" | "discarded";
  saved: string[];
};

export type BrowserSession = {
  id: string;
  url: string;
  title: string;
  can_back: boolean;
  can_forward: boolean;
  loading: boolean;
  frame?: string;
  width: number;
  height: number;
};

export type BrowserEngineStatus = {
  /** Engine of the live session, `null` when nothing is open. */
  engine: string | null;
  /** Badge text, for example `Obscura Stealth`. */
  label: string;
  stealth: boolean;
  /** Engines with a binary on this device. Empty on Android. */
  available: { id: string; label: string }[];
  profile: string;
};

export type BrowserText = {
  id: string;
  url: string;
  title: string;
  text: string;
};

export type ExecutionMode = "manual" | "normal" | "auto";

export type SubscriptionTier = "free" | "pro";

export type SubscriptionQuotas = {
  /** `null` means unlimited, which is what Pro gets. */
  voice_calls_per_day: number | null;
  voice_calls_today: number;
  voice_calls_remaining: number | null;
  background_autopilot: boolean;
  briefing_calls: boolean;
  docvault: boolean;
  priority_updates: boolean;
};

export type SubscriptionPrice = {
  amount_idr: number;
  unit_idr: number;
  units: number;
  period_days: number;
};

export type SubscriptionStatus = {
  tier: SubscriptionTier;
  device_id: string;
  order_id: string | null;
  /** Unix seconds, `null` on the free tier. */
  expires_at: number | null;
  days_remaining: number;
  checkout_url: string;
  /** False when this build has no pinned verifier key. */
  verifier_ready: boolean;
  price: SubscriptionPrice;
  quotas: SubscriptionQuotas;
};

export type VerifySubscriptionResponse = {
  ok: boolean;
  renewed: boolean;
  status: SubscriptionStatus;
};

/** The signed-in Axo account, as the local engine reports it. */
export type AuthUser = {
  name: string;
  email: string;
};

export type AuthDevices = {
  active: number;
  max: number;
};

export type AuthMe = {
  authenticated: boolean;
  user: AuthUser | null;
  devices: AuthDevices | null;
  device_id: string;
};

export type AuthSignInResponse = {
  ok: boolean;
  authenticated: boolean;
  user: AuthUser;
  devices: AuthDevices;
  subscription: SubscriptionStatus;
  /** Set when the Pro certificate could not be stored, e.g. wrong device. */
  warning: string | null;
};

export type VoiceSessionResponse = {
  ok: boolean;
  tier: SubscriptionTier;
  remaining: number | null;
};

export type UpdateChannel = "pro" | "free";

export type UpdateAsset = {
  name: string;
  url: string;
  size: number;
};

export type UpdateRelease = {
  version: string;
  tag: string;
  notes: string;
  url: string;
  prerelease: boolean;
  published_at: string | null;
  assets: UpdateAsset[];
};

export type UpdateInstalled = {
  version: string;
  channel: UpdateChannel;
  applied_at: number;
  path: string;
  files: number;
  bytes: number;
};

export type UpdateCheck = {
  current: string;
  channel: UpdateChannel;
  latest: string | null;
  update_available: boolean;
  release: UpdateRelease | null;
  bundle: UpdateAsset | null;
  installed: UpdateInstalled | null;
  silent: boolean;
};

export type UpdateApplyResponse = {
  ok: boolean;
  installed: UpdateInstalled;
  reload_required: boolean;
  skills: number;
};

/** Which copy of the UI the engine is willing to serve. */
export type ActiveWebServing = "staged" | "bundled" | "external";

export type ActiveWeb = {
  serving: ActiveWebServing;
  current: string;
  version: string | null;
  web_dir: string | null;
  installed: UpdateInstalled | null;
};
