// D10 (trial-25 plan): once the app's daily model-call cap is reached, every
// model route answers 429 `daily_limit` (`composer::model::daily_limit`).
// The canvas says so in these words wherever an AI request was refused.
export const DAILY_LIMIT_CODE = 'daily_limit';
export const DAILY_LIMIT_MESSAGE = "Today's AI limit for this workspace is reached. Building apps and Ask pause until midnight UTC; your apps and entries keep working.";
// APP-215 (content M3): the same code with `"scope":"member"` is the member's
// own daily allowance (`composer::model::daily_limit_for`), so the words say
// it is theirs and that nobody else is paused.
export const MEMBER_DAILY_LIMIT_MESSAGE = "You've used your AI allowance for today. Building apps and Ask resume for you at 00:00 UTC; your apps and entries keep working.";
const object = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null && !Array.isArray(value);
/** Whether a problem body is the daily-limit refusal. */
export function isDailyLimit(body: unknown): boolean {
  return object(body) && body.code === DAILY_LIMIT_CODE;
}
/**
 * Release I (design section 6): the member's sentence with the number of
 * calls their allowance holds, as `composer::model::member_daily_limit_text`
 * writes it. The number counts model calls, so the words say "calls".
 */
export function memberDailyLimitMessage(allowance: number): string {
  return `You've used today's AI allowance (${allowance} ${allowance === 1 ? 'call' : 'calls'}). Building apps and Ask resume for you at 00:00 UTC; your apps and entries keep working.`;
}
/**
 * The daily-limit sentence for a problem body: the member's own when the
 * server scoped it to them (with the body's `allowance` when it carries a
 * whole number, release I), else the workspace's. A body without
 * `allowance` (a page open across the release) reads as before.
 */
export function dailyLimitMessage(body: unknown): string {
  if (!object(body) || body.scope !== 'member') return DAILY_LIMIT_MESSAGE;
  const allowance = body.allowance;
  return typeof allowance === 'number' && Number.isSafeInteger(allowance) && allowance >= 0
    ? memberDailyLimitMessage(allowance)
    : MEMBER_DAILY_LIMIT_MESSAGE;
}
