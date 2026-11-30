import { isDesktop } from '../../lib/tauriBridge'
import { useLookItStore } from '../../store/useLookItStore'

export function TelemetryIndicator() {
  const status = useLookItStore((s) => s.telemetryStatus)
  const label = status.listening ? '服务运行中' : isDesktop ? '服务离线' : '浏览器预览 · 离线'
  return (
    <small
      className={'state-label tone-' + (status.listening ? 'tertiary' : 'warning')}
      title={status.error ?? undefined}
    >
      <i className="status-dot" />
      {label} · 127.0.0.1:{status.port}
    </small>
  )
}
