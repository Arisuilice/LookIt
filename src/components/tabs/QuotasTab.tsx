import { useState, type FormEvent } from 'react'
import {
  CalendarDays,
  ChevronDown,
  ChevronRight,
  History,
  Pencil,
  Plus,
  RefreshCw,
  Ticket,
  Trash2,
} from 'lucide-react'
import { useCountdownTick } from '../../hooks/useCountdownTick'
import { countdown, daysLeft } from '../../lib/quota'
import { useLookItStore } from '../../store/useLookItStore'
import type { QuotaWindow, SubscriptionQuota } from '../../types/lookit'
import { QuotaBar } from '../common/QuotaBar'
import { ProviderIcon } from '../common/ProviderIcon'

function localTime(iso: string) {
  const d = new Date(iso)
  return new Date(d.getTime() - d.getTimezoneOffset() * 60_000).toISOString().slice(0, 19)
}

function Calibration({
  quota,
  window: w,
  close,
}: {
  quota: SubscriptionQuota
  window: QuotaWindow
  close: () => void
}) {
  const save = useLookItStore((s) => s.upsertQuota)
  const [max, setMax] = useState(quota.resetCardLimit)
  const submit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    const form = new FormData(event.currentTarget)
    const reset = new Date(String(form.get('reset')))
    const changed = {
      ...quota,
      expiresOn: String(form.get('expiry')),
      resetCards: Number(form.get('cards')),
      resetCardLimit: max,
      autoRenew: form.has('auto'),
      source: 'manual' as const,
      windows: quota.windows.map((win) =>
        win.id === w.id
          ? {
              ...win,
              remaining: Number(form.get('remaining')),
              resetsAt: reset.toISOString(),
              billingDay: reset.getUTCDate(),
            }
          : win,
      ),
    }
    if (await save(changed)) close()
  }
  return (
    <form className="edit-form" data-keyboard onSubmit={submit}>
      <label>
        剩余额度（%）
        <input
          name="remaining"
          type="number"
          min="0"
          max="100"
          required
          defaultValue={w.remaining}
        />
      </label>
      <label>
        订阅到期日
        <input name="expiry" type="date" required defaultValue={quota.expiresOn} />
      </label>
      <label className="wide">
        下次刷新（本地时间）
        <input
          name="reset"
          type="datetime-local"
          step="1"
          required
          defaultValue={localTime(w.resetsAt)}
        />
      </label>
      <label>
        可用重置卡
        <input
          name="cards"
          type="number"
          min="0"
          max={max}
          required
          defaultValue={quota.resetCards}
        />
      </label>
      <label>
        重置卡总数
        <input
          type="number"
          min="0"
          max="9999"
          required
          value={max}
          onChange={(e) => setMax(Number(e.target.value))}
        />
      </label>
      <label className="inline-label">
        <input name="auto" type="checkbox" defaultChecked={quota.autoRenew} />
        自动续费
      </label>
      <div className="actions">
        <button type="button" onClick={close}>
          取消
        </button>
        <button className="primary-btn">保存校准</button>
      </div>
    </form>
  )
}

function AddQuota({ close }: { close: () => void }) {
  const { upsertQuota, selectProvider } = useLookItStore()
  const submit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    const form = new FormData(event.currentTarget)
    const providerId = `custom-${crypto.randomUUID()}` as const
    const hours = Number(form.get('hours')),
      due = new Date(Date.now() + hours * 3_600_000)
    const count = Number(form.get('cards'))
    const ok = await upsertQuota({
      providerId,
      name: String(form.get('name')).trim(),
      plan: String(form.get('plan')).trim(),
      expiresOn: String(form.get('expiry')),
      autoRenew: form.has('auto'),
      resetCards: count,
      resetCardLimit: count,
      windows: [
        {
          id: 'main',
          label: hours + 'h 额度窗口',
          cadence: 'rolling',
          periodHours: hours,
          remaining: Number(form.get('remaining')),
          resetsAt: due.toISOString(),
          billingDay: due.getUTCDate(),
        },
      ],
      source: 'manual',
      burnRate: null,
      resetLog: [],
    })
    if (ok) {
      close()
      selectProvider(providerId)
    }
  }
  return (
    <form className="tonal-card edit-form" onSubmit={submit} data-keyboard>
      <h3 className="wide">添加订阅工具</h3>
      <label>
        工具名称
        <input name="name" maxLength={64} required pattern={'.*\\S.*'} placeholder="工具名称" />
      </label>
      <label>
        订阅方案
        <input name="plan" maxLength={64} required pattern={'.*\\S.*'} placeholder="例如 Pro" />
      </label>
      <label>
        刷新周期（小时）
        <input name="hours" type="number" min="1" max="8784" required defaultValue="5" />
      </label>
      <label>
        剩余额度（%）
        <input name="remaining" type="number" min="0" max="100" required defaultValue="100" />
      </label>
      <label>
        订阅到期日
        <input name="expiry" type="date" required />
      </label>
      <label>
        重置卡数量
        <input name="cards" type="number" min="0" max="9999" required defaultValue="0" />
      </label>
      <label className="inline-label">
        <input name="auto" type="checkbox" />
        自动续费
      </label>
      <div className="actions">
        <button type="button" onClick={close}>
          取消
        </button>
        <button className="primary-btn">添加</button>
      </div>
    </form>
  )
}

function QuotaCard({ quota: q, now }: { quota: SubscriptionQuota; now: number }) {
  const { selectedProviderId, selectProvider, useResetCard, deleteQuota, privacyMode } =
    useLookItStore()
  const open = q.providerId === selectedProviderId
  const [target, setTarget] = useState(q.windows[0].id)
  const [action, setAction] = useState<'reset' | 'edit' | 'delete' | null>(null)
  const selected = q.windows.find((w) => w.id === target) ?? q.windows[0]
  const left = daysLeft(q.expiresOn, now)
  const tone = left < 0 ? 'error' : left <= 7 ? 'warning' : ''
  const toggle = () => {
    setAction(null)
    selectProvider(open ? null : q.providerId)
  }
  const beginReset = () => {
    selectProvider(q.providerId)
    setAction('reset')
  }
  const source = { estimated: '估算', manual: '手动', live: '实时' }[q.source]
  return (
    <article
      id={'quota-' + q.providerId}
      className={'tonal-card quota-card' + (open ? ' selected' : '')}
    >
      <button className="quota-heading" onClick={toggle} aria-expanded={open}>
        <ProviderIcon id={q.providerId} size={28} />
        <strong className="ellipsis">{q.name}</strong>
        <span className="plan-tag ellipsis">{privacyMode ? '•••' : q.plan}</span>
        <small className="sync-label push">
          <i className={'status-dot ' + (q.source === 'live' ? 'tone-tertiary' : '')} />
          {source}
        </small>
        {open ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
      </button>
      <div className="quota-tracks">
        {q.windows.map((w) => (
          <div className="quota-track" key={w.id}>
            <div className="line">
              <span>{w.label}</span>
              <small className="num push" title="距离下次刷新">
                {countdown(w.resetsAt, now, true)}
              </small>
              <strong className="num pct">{w.remaining}%</strong>
            </div>
            <QuotaBar value={w.remaining} label={w.label + '剩余'} />
          </div>
        ))}
      </div>
      <div className="quota-meta">
        <div title={'订阅到期日 ' + q.expiresOn} className={'expiry tone-' + (tone || 'muted')}>
          <CalendarDays size={13} />
          <span>
            {q.expiresOn.slice(5).replace('-', '/')} 到期 ·{' '}
            {left < 0 ? '已过期' : left === 0 ? '今天' : '剩 ' + left + ' 天'}
          </span>
          {q.autoRenew && (
            <span className="renewal" title="自动续费">
              <RefreshCw size={10} />
              续费
            </span>
          )}
        </div>
        <div className="card-ledger">
          <Ticket size={13} />
          <span>
            重置卡 {q.resetCards}/{q.resetCardLimit} 张
          </span>
          <button onClick={beginReset} disabled={q.resetCards === 0}>
            使用 1 张
          </button>
        </div>
      </div>
      {open && (
        <div className="quota-detail">
          <div className="detail-row">
            <small>消耗速率</small>
            <span>{q.burnRate === null ? '暂无估算' : '约 ' + q.burnRate + '% / 小时'}</span>
          </div>
          <div className="window-choice">
            <small>操作窗口</small>
            <div className="filters">
              {q.windows.map((w) => (
                <button
                  key={w.id}
                  aria-pressed={w.id === selected.id}
                  onClick={() => setTarget(w.id)}
                >
                  {w.label}
                </button>
              ))}
            </div>
          </div>
          {action === 'reset' && (
            <div className="confirm-line">
              <span>使用 1 张卡将「{selected.label}」恢复至 100%？</span>
              <div className="actions">
                <button onClick={() => setAction(null)}>取消</button>
                <button
                  className="primary-btn"
                  onClick={() => {
                    setAction(null)
                    void useResetCard(q.providerId, selected.id)
                  }}
                >
                  确认使用
                </button>
              </div>
            </div>
          )}
          <details className="log">
            <summary>
              <History size={13} />
              重置记录 <span className="num">{q.resetLog.length}</span>
              <ChevronDown size={12} />
            </summary>
            {q.resetLog.map((log) => (
              <div className="detail-row" key={log.id}>
                <small>
                  {new Date(log.usedAt).toLocaleString('zh-CN', {
                    month: '2-digit',
                    day: '2-digit',
                    hour: '2-digit',
                    minute: '2-digit',
                  })}
                </small>
                <span>
                  {q.windows.find((w) => w.id === log.windowId)?.label} · {log.previousRemaining}% →
                  100%
                </span>
              </div>
            ))}
            {!q.resetLog.length && <small>尚未使用重置卡</small>}
          </details>
          {action === 'edit' ? (
            <Calibration
              key={selected.id}
              quota={q}
              window={selected}
              close={() => setAction(null)}
            />
          ) : (
            <div className="line">
              <button className="text-btn" onClick={() => setAction('edit')}>
                <Pencil />
                手动校准
              </button>
              <button className="text-btn push" onClick={() => setAction('delete')}>
                <Trash2 />
                移除工具
              </button>
            </div>
          )}
          {action === 'delete' && (
            <div className="confirm-line">
              <span>移除 {q.name} 和对应重置记录？</span>
              <div className="actions">
                <button onClick={() => setAction(null)}>取消</button>
                <button className="danger-btn" onClick={() => void deleteQuota(q.providerId)}>
                  确认移除
                </button>
              </div>
            </div>
          )}
        </div>
      )}
    </article>
  )
}

export function QuotasTab() {
  const quotas = useLookItStore((s) => s.quotas)
  const now = useCountdownTick()
  const [adding, setAdding] = useState(false)
  return (
    <div className="tab-content">
      <div className="section-head">
        <h2>订阅工具</h2>
        <small>{quotas.length} 个工具</small>
      </div>
      <div className="card-list">
        {quotas.map((q) => (
          <QuotaCard key={q.providerId} quota={q} now={now} />
        ))}
      </div>
      {adding ? (
        <AddQuota close={() => setAdding(false)} />
      ) : (
        <button className="add-tool" onClick={() => setAdding(true)}>
          <Plus size={14} />
          添加订阅工具
        </button>
      )}
    </div>
  )
}
