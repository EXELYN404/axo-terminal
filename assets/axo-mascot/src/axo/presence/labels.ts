import { I18nKey } from "#/i18n/declaration";
import type { AxoPresencePhase } from "./presence-store";

/** The one wording for each busy phase, shared by every presence surface. */
export const PRESENCE_LABEL_KEY: Record<
  Exclude<AxoPresencePhase, "idle">,
  I18nKey
> = {
  thinking: I18nKey.AXO$PRESENCE_THINKING,
  working: I18nKey.AXO$PRESENCE_WORKING,
  waiting: I18nKey.AXO$PRESENCE_WAITING,
  error: I18nKey.AXO$PRESENCE_ERROR,
};
