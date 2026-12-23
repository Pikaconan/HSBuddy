import React from "react";

interface BrandLogoProps {
  size?: "sm" | "md";
  className?: string;
}

/**
 * HearthLens（炉镜）「暗黑冷蓝光学透镜」矢量徽标：
 * - 深邃暗夜蓝渐变圆角方框底 + 细腻 1px 微亮边（深色模式不融进侧边栏）
 * - 居中极简竖版卡牌轮廓（冷银蓝微透描边）
 * - 居中磨砂银蓝光学透镜圆环（斜向光学反光）
 * - 居中多面体冰蓝法力水晶菱镜（多切面渐变 + 横向高光折射 + 柔和蓝光氛围）
 * 所有 SVG defs ID 通过 React.useId() 生成，避免多处渲染时冲突。
 */
export const BrandLogo: React.FC<BrandLogoProps> = ({ size = "md", className = "" }) => {
  const dim = size === "sm" ? "h-7 w-7 rounded-lg" : "h-9 w-9 rounded-[11px]";
  const uid = React.useId().replace(/[^a-zA-Z0-9_-]/g, "");
  const id = (name: string) => `hl-${uid}-${name}`;
  const url = (name: string) => `url(#${id(name)})`;

  return (
    <div
      className={`relative flex shrink-0 items-center justify-center overflow-hidden ring-1 ring-black/10 dark:ring-white/15 shadow-[0_3px_10px_rgba(8,15,28,0.28)] dark:shadow-[0_3px_12px_rgba(0,0,0,0.55)] transition-colors duration-200 ${dim} ${className}`}
      style={{
        background: "linear-gradient(145deg, #2a3a52 0%, #172235 52%, #0a101d 100%)",
      }}
      aria-hidden="true"
    >
      <svg
        viewBox="0 0 64 64"
        fill="none"
        xmlns="http://www.w3.org/2000/svg"
        className="h-full w-full"
      >
        <defs>
          <linearGradient
            id={id("cardStroke")}
            x1="17"
            y1="10"
            x2="48"
            y2="54"
            gradientUnits="userSpaceOnUse"
          >
            <stop stopColor="#d7e9ff" stopOpacity="0.55" />
            <stop offset="0.5" stopColor="#9db9d8" stopOpacity="0.22" />
            <stop offset="1" stopColor="#7ea2c9" stopOpacity="0.38" />
          </linearGradient>
          <linearGradient
            id={id("cardFill")}
            x1="32"
            y1="9"
            x2="32"
            y2="55"
            gradientUnits="userSpaceOnUse"
          >
            <stop stopColor="#9dc4f0" stopOpacity="0.12" />
            <stop offset="0.55" stopColor="#0f1a2c" stopOpacity="0.05" />
            <stop offset="1" stopColor="#050a13" stopOpacity="0.25" />
          </linearGradient>
          <linearGradient
            id={id("lensRing")}
            x1="17"
            y1="17"
            x2="47"
            y2="47"
            gradientUnits="userSpaceOnUse"
          >
            <stop stopColor="#f2f9ff" stopOpacity="0.95" />
            <stop offset="0.24" stopColor="#b9d3ee" stopOpacity="0.78" />
            <stop offset="0.5" stopColor="#7897b9" stopOpacity="0.55" />
            <stop offset="0.72" stopColor="#a9c8e8" stopOpacity="0.72" />
            <stop offset="1" stopColor="#e5f3ff" stopOpacity="0.9" />
          </linearGradient>
          <radialGradient
            id={id("lensInner")}
            cx="0"
            cy="0"
            r="1"
            gradientUnits="userSpaceOnUse"
            gradientTransform="translate(32 32) rotate(90) scale(15)"
          >
            <stop stopColor="#0c1626" stopOpacity="0.96" />
            <stop offset="0.62" stopColor="#101c30" stopOpacity="0.9" />
            <stop offset="1" stopColor="#1a2c47" stopOpacity="0.86" />
          </radialGradient>
          <linearGradient
            id={id("lensSheen")}
            x1="22"
            y1="18"
            x2="38"
            y2="27"
            gradientUnits="userSpaceOnUse"
          >
            <stop stopColor="#ffffff" stopOpacity="0.62" />
            <stop offset="1" stopColor="#ffffff" stopOpacity="0" />
          </linearGradient>
          <radialGradient
            id={id("glow")}
            cx="0"
            cy="0"
            r="1"
            gradientUnits="userSpaceOnUse"
            gradientTransform="translate(32 32.5) rotate(90) scale(17.5)"
          >
            <stop stopColor="#38bdf8" stopOpacity="0.5" />
            <stop offset="0.55" stopColor="#2563eb" stopOpacity="0.2" />
            <stop offset="1" stopColor="#1d4ed8" stopOpacity="0" />
          </radialGradient>
          <linearGradient
            id={id("facetTL")}
            x1="32"
            y1="21"
            x2="24"
            y2="33"
            gradientUnits="userSpaceOnUse"
          >
            <stop stopColor="#dff6ff" />
            <stop offset="0.55" stopColor="#8fdcff" />
            <stop offset="1" stopColor="#38bdf8" />
          </linearGradient>
          <linearGradient
            id={id("facetTR")}
            x1="32"
            y1="21"
            x2="40"
            y2="33"
            gradientUnits="userSpaceOnUse"
          >
            <stop stopColor="#c3ecff" />
            <stop offset="0.55" stopColor="#5bc7fb" />
            <stop offset="1" stopColor="#2b8fe6" />
          </linearGradient>
          <linearGradient
            id={id("facetBL")}
            x1="24"
            y1="32"
            x2="32"
            y2="43"
            gradientUnits="userSpaceOnUse"
          >
            <stop stopColor="#7dd3fc" />
            <stop offset="0.55" stopColor="#38bdf8" />
            <stop offset="1" stopColor="#1d6fe0" />
          </linearGradient>
          <linearGradient
            id={id("facetBR")}
            x1="40"
            y1="32"
            x2="32"
            y2="43"
            gradientUnits="userSpaceOnUse"
          >
            <stop stopColor="#60c8ff" />
            <stop offset="0.55" stopColor="#2f9bf0" />
            <stop offset="1" stopColor="#2563eb" />
          </linearGradient>
          <linearGradient
            id={id("refraction")}
            x1="24"
            y1="32.3"
            x2="40"
            y2="32.3"
            gradientUnits="userSpaceOnUse"
          >
            <stop stopColor="#ffffff" stopOpacity="0.2" />
            <stop offset="0.5" stopColor="#f0fbff" stopOpacity="0.95" />
            <stop offset="1" stopColor="#bae6fd" stopOpacity="0.35" />
          </linearGradient>
        </defs>

        {/* 极简竖版卡牌轮廓 */}
        <rect
          x="16.2"
          y="9.4"
          width="31.6"
          height="45.2"
          rx="5.4"
          fill={url("cardFill")}
          stroke={url("cardStroke")}
          strokeWidth="1.7"
        />
        <rect
          x="18.3"
          y="11.5"
          width="27.4"
          height="41"
          rx="3.8"
          stroke="#cfe4fa"
          strokeOpacity="0.14"
          strokeWidth="0.8"
        />

        {/* 柔和蓝光氛围 */}
        <circle cx="32" cy="32.5" r="17.5" fill={url("glow")} />

        {/* 磨砂银蓝光学透镜圆环 */}
        <circle cx="32" cy="32" r="15.9" stroke={url("lensRing")} strokeWidth="3.6" />
        <circle
          cx="32"
          cy="32"
          r="14.1"
          fill={url("lensInner")}
          stroke="#0a1220"
          strokeOpacity="0.65"
          strokeWidth="0.7"
        />
        <circle
          cx="32"
          cy="32"
          r="17.7"
          stroke="#eaf5ff"
          strokeOpacity="0.28"
          strokeWidth="0.6"
        />
        <path
          d="M21.8 21.6A14.9 14.9 0 0 1 39.8 20.2"
          stroke={url("lensSheen")}
          strokeWidth="1.15"
          strokeLinecap="round"
        />
        <path
          d="M44.6 40.8A14.9 14.9 0 0 1 27.4 44.6"
          stroke="#dff2ff"
          strokeOpacity="0.26"
          strokeWidth="0.8"
          strokeLinecap="round"
        />

        {/* 多面体冰蓝法力水晶菱镜 */}
        <g>
          <polygon points="32,21.1 24.4,32.3 32,32.3" fill={url("facetTL")} />
          <polygon points="32,21.1 39.6,32.3 32,32.3" fill={url("facetTR")} />
          <polygon points="24.4,32.3 32,43.4 32,32.3" fill={url("facetBL")} />
          <polygon points="39.6,32.3 32,43.4 32,32.3" fill={url("facetBR")} />
          <path
            d="M32 21.1V43.4M24.4 32.3H39.6"
            stroke="#e8f8ff"
            strokeOpacity="0.38"
            strokeWidth="0.35"
          />
          <polygon
            points="32,21.1 24.4,32.3 32,43.4 39.6,32.3"
            stroke="#eaf8ff"
            strokeOpacity="0.55"
            strokeWidth="0.45"
            strokeLinejoin="round"
          />
          <path
            d="M24.6 32.3H39.4"
            stroke={url("refraction")}
            strokeWidth="0.85"
            strokeLinecap="round"
          />
          <path
            d="M29.6 23.6L31.2 26.2"
            stroke="#ffffff"
            strokeOpacity="0.7"
            strokeWidth="0.55"
            strokeLinecap="round"
          />
        </g>
      </svg>
    </div>
  );
};
