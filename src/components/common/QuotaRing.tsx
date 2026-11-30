import { quotaTone } from '../../lib/quota'

export function QuotaRing({ value, size = 16 }: { value: number | undefined; size?: number }) {
  return (
    <svg
      className={'gauge tone-' + quotaTone(value ?? 100)}
      aria-hidden="true"
      width={size}
      height={size}
      viewBox="0 0 32 32"
    >
      <circle cx="16" cy="16" r="12.5" className="ring-track" />
      {value !== undefined && (
        <circle
          cx="16"
          cy="16"
          r="12.5"
          pathLength="100"
          strokeDasharray={value + ' 100'}
          transform="rotate(-90 16 16)"
          strokeLinecap="round"
        />
      )}
    </svg>
  )
}
