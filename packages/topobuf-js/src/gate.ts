import { aborted, integer, TopoBufError } from './errors.js';
type Waiter = { resolve: (release: () => void) => void; reject: (e: unknown) => void; cleanup: () => void };
export class Gate {
  private used = 0; private closed = false; private readonly waiting: Waiter[] = [];
  constructor(private readonly size: number, private readonly maxQueue: number) {
    integer(size, 1, 32, 'maxConcurrentReads'); integer(maxQueue, 0, 1024, 'maxQueuedReads');
  }
  async acquire(signal?: AbortSignal): Promise<() => void> {
    aborted(signal); if (this.closed) throw new TopoBufError('CLOSED', 'Dataset is closed');
    if (this.used < this.size) { this.used++; return this.releaseOnce(); }
    if (this.waiting.length >= this.maxQueue) throw new TopoBufError('QUEUE_FULL', 'Read queue is full');
    return new Promise((resolve, reject) => {
      const onAbort = () => {
        const i = this.waiting.indexOf(w); if (i >= 0) this.waiting.splice(i, 1);
        w.cleanup(); reject(signal?.reason ?? new DOMException('Aborted', 'AbortError'));
      };
      const w: Waiter = { resolve, reject, cleanup: () => signal?.removeEventListener('abort', onAbort) };
      this.waiting.push(w); signal?.addEventListener('abort', onAbort, { once: true });
    });
  }
  private releaseOnce(): () => void {
    let released = false;
    return () => {
      if (released) return; released = true;
      const next = this.waiting.shift();
      if (next) { next.cleanup(); next.resolve(this.releaseOnce()); } else this.used--;
    };
  }
  close(): void {
    this.closed = true;
    for (const w of this.waiting.splice(0)) { w.cleanup(); w.reject(new TopoBufError('CLOSED', 'Dataset is closed')); }
  }
}
