import { useLookItStore } from '../store/useLookItStore'
import { useCountdownTick } from '../hooks/useCountdownTick'
import { countdown, daysLeft, quotaSignals } from '../lib/quota'
import { QuotaRing } from './common/QuotaRing'

export function CompactPill() {
  const { tasks, quotas, setMode } = useLookItStore()
  const now = useCountdownTick()
  const alert = tasks.find((t) => t.status === 'needs_approval')
  const { tightest, soonest } = quotaSignals(quotas)
  const expires = quotas.some((q) => {
    const days = daysLeft(q.expiresOn, now)
    return days !== null && days <= 7
  })
  return (
    <button className="compact-face" onClick={() => setMode('expanded')} aria-label="展开 LookIt">
      <span className={'pill-signal ' + (alert ? 'attention-signal' : 'tone-primary')}>
        <i className={'status-dot ' + (alert ? '' : 'pulse')} />
        {alert
          ? '待确认 · ' + alert.agentName.split(' ')[0]
          : tasks.filter((t) => t.status === 'running').length + ' 运行中'}
      </span>
      <span className="pill-divider" />
      <span className="pill-quota num">
        <QuotaRing value={tightest?.remaining} />
        {tightest ? tightest.remaining + '%' : '—'}
        {soonest && (
          <span className="secondary">
            · {countdown(soonest.resetsAt, now).replaceAll(' ', '')}
          </span>
        )}
        {expires && <i className="expiry-dot" title="有订阅将在 7 天内到期或已到期" />}
      </span>
    </button>
  )
}
