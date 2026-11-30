export type ProviderId = 'claude' | 'cursor' | 'codex' | 'antigravity' | `custom-${string}`
export type IslandMode = 'compact' | 'peek' | 'expanded'
export type ActiveTab = 'overview' | 'tasks' | 'quotas'
export type TaskStatus = 'needs_approval' | 'failed' | 'running' | 'completed'
export interface QuotaWindow {
  id: string
  label: string
  cadence: 'rolling' | 'daily' | 'weekly' | 'monthly'
  periodHours: number
  billingDay: number
  remaining: number
  resetsAt: string
}
export interface ResetCardLog {
  id: string
  windowId: string
  usedAt: string
  previousRemaining: number
}
export interface SubscriptionQuota {
  providerId: ProviderId
  name: string
  plan: string
  windows: QuotaWindow[]
  expiresOn: string
  autoRenew: boolean
  resetCards: number
  resetCardLimit: number
  source: 'estimated' | 'manual' | 'live'
  burnRate: number | null
  resetLog: ResetCardLog[]
}
export interface AgentTask {
  id: string
  agentId: string
  origin?: 'demo' | 'telemetry' | 'local'
  updatedAt?: string
  agentName: string
  workspace: string
  title: string
  currentStep: string
  status: TaskStatus
  step: number
  totalSteps: number
  progress: number | null
  startedAt: string
  finishedAt: string | null
}
export interface LookItSettings {
  triggerMode: 'hover-peek' | 'click'
  anchor: 'left' | 'center' | 'right'
  monitor: string
  offsetY: number
  theme: 'dark' | 'light'
  privacyMode: boolean
  fullscreenAutoHide: boolean
  localScannerEnabled: boolean
  authToken: string
}
export interface Snapshot {
  revision?: number
  quotas: SubscriptionQuota[]
  tasks: AgentTask[]
  settings: LookItSettings
}
export interface TelemetryStatus {
  listening: boolean
  port: number
  error: string | null
  detectedAgents: string[]
  lastScanAt: string | null
}
export interface HitRect {
  x: number
  y: number
  width: number
  height: number
}
