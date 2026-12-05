/**
 * Serializes page requests for one member-history view and ties the lock to an epoch.
 * A response from an older member must never release the lock of the current one:
 * otherwise an in-flight "load more" can be started twice for the same cursor.
 */
export class MemberDetailRequestGate {
  private epoch = 0
  private requesting = false

  /** Starts a generation; any request from the previous member becomes stale. */
  begin(): number {
    this.epoch += 1
    this.requesting = false
    return this.epoch
  }

  /** Drops the current generation without starting a new request. */
  invalidate(): void {
    this.epoch += 1
  }

  isCurrent(run: number): boolean {
    return run === this.epoch
  }

  /** Claims the single-flight slot and returns its generation, or null when busy. */
  tryStart(): number | null {
    if (this.requesting) return null
    this.requesting = true
    return this.epoch
  }

  finish(run: number): void {
    if (run === this.epoch) this.requesting = false
  }
}
