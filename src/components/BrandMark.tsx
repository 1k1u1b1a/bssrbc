export function BrandMark() {
  return (
    <span className="brand-mark" aria-hidden="true">
      <svg viewBox="0 0 24 24" fill="none">
        <g transform="translate(5.7 7.6)">
          <rect x="-1.1" y="-4.7" width="2.2" height="3.2" rx="0.55" fill="currentColor" opacity="0.88" />
          <rect x="-1.1" y="-4.7" width="2.2" height="3.2" rx="0.55" fill="currentColor" opacity="0.88" transform="rotate(-48)" />
          <rect x="-1.1" y="-4.7" width="2.2" height="3.2" rx="0.55" fill="currentColor" opacity="0.88" transform="rotate(-96)" />
          <circle r="3.25" fill="currentColor" opacity="0.9" />
          <circle r="2.1" fill="#141b29" />
          <circle r="0.95" fill="#05080f" />
        </g>

        <g transform="translate(18.3 7.6)">
          <rect x="-1.1" y="-4.7" width="2.2" height="3.2" rx="0.55" fill="currentColor" opacity="0.88" />
          <rect x="-1.1" y="-4.7" width="2.2" height="3.2" rx="0.55" fill="currentColor" opacity="0.88" transform="rotate(48)" />
          <rect x="-1.1" y="-4.7" width="2.2" height="3.2" rx="0.55" fill="currentColor" opacity="0.88" transform="rotate(96)" />
          <circle r="3.25" fill="currentColor" opacity="0.9" />
          <circle r="2.1" fill="#141b29" />
          <circle r="0.95" fill="#05080f" />
        </g>

        <rect
          x="3.9"
          y="7.7"
          width="16.2"
          height="13.2"
          rx="3.5"
          fill="#141b29"
          stroke="currentColor"
          strokeWidth="1.4"
          strokeOpacity="0.92"
        />

        <rect
          x="6.2"
          y="10.2"
          width="11.6"
          height="8.2"
          rx="2"
          fill="#05080f"
          stroke="rgba(255,255,255,0.08)"
          strokeWidth="0.6"
        />

        <rect className="brand-mark-eye" x="8.25" y="12" width="2.55" height="3.6" rx="1" fill="currentColor" />
        <rect className="brand-mark-eye" x="13.2" y="12" width="2.55" height="3.6" rx="1" fill="currentColor" />
        <rect x="10.45" y="16.45" width="3.1" height="1" rx="0.5" fill="currentColor" opacity="0.52" />
      </svg>
    </span>
  );
}
