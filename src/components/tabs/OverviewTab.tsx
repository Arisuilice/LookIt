import { Activity, ChevronRight, Layers3, Ticket, Timer } from 'lucide-react'
import { useLookItStore } from '../../store/useLookItStore'
import { useCountdownTick } from '../../hooks/useCountdownTick'
import { attentionQueue, countdown, quotaSignals, shortName, statusInfo } from '../../lib/quota'
import { QuotaRing } from '../common/QuotaRing'
import { QuotaBar } from '../common/QuotaBar'
import { ProviderIcon } from '../common/ProviderIcon'

export function OverviewTab() {
  const { tasks, quotas, privacyMode, acknowledgeTask, selectProvider, setTab } = useLookItStore()
  const now = useCountdownTick()
  const { tightest, soonest, cards, hasResetCards, syncedCount } = quotaSignals(quotas)
  const queue = attentionQueue(tasks).slice(0, 3)
  const today = new Date(now).toDateString()
  const counters = [
    [tasks.filter((t) => t.status === 'running').length, '运行中', 'primary'],
    [tasks.filter((t) => t.status === 'needs_approval').length, '待确认', 'warning'],
    [
      tasks.filter((t) => t.status === 'completed' && t.finishedAt && new Date(t.finishedAt).toDateString() === today).length,
      '今日完成',
      'tertiary',
    ],
  ] as const
  return (
    <div className="tab-content overview">
      <div className="bento">
        <section className="kpi quota-kpi">
          <h2>
            <Layers3 size={13} />
            额度健康
          </h2>
          <div className="kpi-reading">
            <QuotaRing size={31} value={tightest?.remaining} />
            <strong className="num">{tightest ? tightest.remaining + '%' : '—'}</strong>
            <small>最低剩余</small>
          </div>
          <div className="kpi-foot">
            <span title="最近刷新">
              <Timer />
              {tightest ? countdown(soonest?.resetsAt, now) : '未同步'}
            </span>
            <span className="tone-secondary">
              {hasResetCards ? (
                <>
                  <Ticket />
                  {cards} 张
                </>
              ) : (
                `${syncedCount}/${quotas.length} 已同步`
              )}
            </span>
          </div>
        </section>
        <section className="kpi">
          <h2>
            <Activity size={13} />
            任务动态
          </h2>
          <div className="mission-counts">
            {counters.map(([count, label, tone]) => (
              <div key={label}>
                <strong className={'num tone-' + tone}>{count}</strong>
                <small>{label}</small>
              </div>
            ))}
          </div>
        </section>
      </div>
      <section>
        <div className="section-head">
          <h2>关注队列</h2>
          <button className="text-btn" onClick={() => setTab('tasks')}>
            全部任务
            <ChevronRight />
          </button>
        </div>
        <div className="row-group">
          {queue.map((t) => (
            <div key={t.id} className="queue-row">
              <ProviderIcon id={t.agentId} />
              <div className="row-main">
                <strong className="ellipsis">{privacyMode ? '私密任务' : t.title}</strong>
                <div className="line task-meta">
                  <small className="ellipsis">{privacyMode ? t.agentName : t.currentStep}</small>
                  <small className="num">
                    {t.totalSteps ? `${t.step}/${t.totalSteps}` : t.step ? `${t.step} 步` : null}
                  </small>
                  <QuotaBar
                    value={t.progress === null ? null : t.progress * 100}
                    tone={statusInfo[t.status][1]}
                    label="任务进度"
                  />
                </div>
              </div>
              {t.status === 'needs_approval' || t.status === 'failed' ? (
                <button
                  className={'chip tone-' + statusInfo[t.status][1]}
                  onClick={() => void acknowledgeTask(t.id)}
                  title="标记已解决"
                >
                  {statusInfo[t.status][0]}
                  <ChevronRight size={11} />
                </button>
              ) : (
                <span className={'state-label tone-' + statusInfo[t.status][1]}>
                  <i className="status-dot" />
                  {statusInfo[t.status][0]}
                </span>
              )}
            </div>
          ))}
          {!queue.length && <p className="empty">当前没有待关注的任务</p>}
        </div>
      </section>
      <section>
        <div className="section-head">
          <h2>额度观察</h2>
          <button className="text-btn" onClick={() => setTab('quotas')}>
            管理额度
            <ChevronRight />
          </button>
        </div>
        <div className="row-group">
          {quotas.map((q) => {
            const signal = quotaSignals([q])
            return (
              <button
                key={q.providerId}
                className="watch-row"
                onClick={() => selectProvider(q.providerId)}
              >
                <ProviderIcon id={q.providerId} size={23} />
                <span className="watch-name ellipsis">{shortName(q.name)}</span>
                <span className="plan-tag ellipsis">{privacyMode ? '•••' : q.plan}</span>
                {signal.tightest ? (
                  <>
                    <QuotaBar value={signal.tightest.remaining} />
                    <small className="num watch-time">
                      {countdown(signal.soonest?.resetsAt, now)}
                    </small>
                  </>
                ) : (
                  <small className="quota-unsynced push">未同步额度</small>
                )}
                {signal.hasResetCards ? (
                  <span className="card-count">
                    {q.resetCards ? `卡×${q.resetCards}` : '卡已用完'}
                  </span>
                ) : (
                  signal.tightest && <small className="num">{signal.tightest.remaining}%</small>
                )}
              </button>
            )
          })}
          {!quotas.length && <p className="empty">可在额度页添加订阅工具</p>}
        </div>
      </section>
    </div>
  )
}
