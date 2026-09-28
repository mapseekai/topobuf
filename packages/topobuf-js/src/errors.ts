export class TopoBufError extends Error {
  constructor(public readonly code: string, message: string, options?: ErrorOptions) {
    super(message, options); this.name = 'TopoBufError';
  }
}
export function check(ok: unknown, code: string, message: string): asserts ok {
  if (!ok) throw new TopoBufError(code, message);
}
export function aborted(signal?: AbortSignal): void {
  if (signal?.aborted) throw signal.reason ?? new DOMException('Aborted', 'AbortError');
}
export function safeNumber(value: bigint, label: string): number {
  check(value >= 0n && value <= BigInt(Number.MAX_SAFE_INTEGER), 'BUDGET', `${label} exceeds safe integer range`);
  return Number(value);
}
export function integer(value: number, min: number, max: number, name: string): number {
  check(Number.isSafeInteger(value) && value >= min && value <= max, 'OPTIONS', `${name} is out of range`);
  return value;
}
