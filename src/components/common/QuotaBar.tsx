import { quotaTone } from '../../lib/quota'

export function QuotaBar({
  value,
  tone,
  label = '剩余额度',
}: {
  value: number | null
  tone?: string
  label?: string
}) {
  return (
    <span
      role="progressbar"
      aria-label={label}
      aria-valuenow={value ?? undefined}
      aria-valuemin={0}
      aria-valuemax={100}
      className={
        'track tone-' + (tone || quotaTone(value ?? 100)) + (value === null ? ' unknown' : '')
      }
    >
      <span style={{ transform: 'scaleX(' + (value === null ? 0.35 : value / 100) + ')' }} />
    </span>
  )
}
