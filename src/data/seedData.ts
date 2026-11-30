import fixture from './demo.json'
import type { AgentTask, Snapshot, SubscriptionQuota } from '../types/lookit'

export function createSeed(now = Date.now()): Snapshot {
  const delta = now - Date.parse(fixture.epoch)
  const shift = (value: string) => new Date(Date.parse(value) + delta).toISOString()
  const quotas = structuredClone(fixture.quotas) as SubscriptionQuota[]
  for (const quota of quotas) {
    quota.expiresOn = shift(quota.expiresOn + 'T12:00:00Z').slice(0, 10)
    for (const window of quota.windows) {
      window.resetsAt = shift(window.resetsAt)
      window.billingDay = new Date(window.resetsAt).getUTCDate()
    }
    for (const log of quota.resetLog) log.usedAt = shift(log.usedAt)
  }
  const tasks = structuredClone(fixture.tasks) as AgentTask[]
  for (const task of tasks) {
    task.startedAt = shift(task.startedAt)
    if (task.finishedAt) task.finishedAt = shift(task.finishedAt)
    task.origin = 'demo'
    task.updatedAt = task.finishedAt ?? task.startedAt
  }
  return {
    quotas,
    tasks,
    settings: {
      triggerMode: 'hover-peek',
      anchor: 'center',
      monitor: 'primary',
      offsetY: 8,
      theme: 'dark',
      privacyMode: false,
      fullscreenAutoHide: true,
      localScannerEnabled: true,
      authToken: crypto.randomUUID(),
    },
  }
}
