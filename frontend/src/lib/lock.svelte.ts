import { api } from './api';

class AppLock {
  on = $state(false);
  locked = $state(false);
  #last = Date.now();

  async start() {
    this.on = await api.appLockSet().catch(() => false);
    this.locked = this.on;
  }

  async refresh() {
    this.on = await api.appLockSet().catch(() => this.on);
    if (!this.on) this.locked = false;
  }

  seen() {
    if (!this.locked) this.#last = Date.now();
  }

  lock() {
    if (this.on) this.locked = true;
  }

  idle(minutes: number) {
    if (this.on && !this.locked && minutes > 0 && Date.now() - this.#last >= minutes * 60_000) this.locked = true;
  }

  async open(password: string) {
    const good = await api.appLockCheck(password);
    if (good) {
      this.locked = false;
      this.#last = Date.now();
    }
    return good;
  }
}

export const lock = new AppLock();
