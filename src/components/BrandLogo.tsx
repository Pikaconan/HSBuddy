import React from "react";

interface BrandLogoProps {
  size?: "sm" | "md";
  className?: string;
}

/**
 * Minimalist monochrome Apple-inspired squircle emblem:
 * - Light mode: deep charcoal/black fill (#1d1d1f) with pure white geometric stacked-card mark
 * - Dark mode: pure off-white fill (#f5f5f7) with deep black geometric stacked-card mark
 */
export const BrandLogo: React.FC<BrandLogoProps> = ({ size = "md", className = "" }) => {
  const dim = size === "sm" ? "h-7 w-7 rounded-lg" : "h-9 w-9 rounded-[11px]";
  const svgDim = size === "sm" ? "h-4 w-4" : "h-5 w-5";

  return (
    <div
      className={`flex shrink-0 items-center justify-center bg-[#1d1d1f] text-[#ffffff] dark:bg-[#f5f5f7] dark:text-[#000000] shadow-[0_3px_10px_rgba(0,0,0,0.16)] dark:shadow-[0_3px_12px_rgba(0,0,0,0.5)] transition-colors duration-200 ${dim} ${className}`}
      aria-hidden="true"
    >
      <svg
        viewBox="0 0 24 24"
        fill="none"
        xmlns="http://www.w3.org/2000/svg"
        className={svgDim}
      >
        {/* Back tilted card silhouette */}
        <rect
          x="7.5"
          y="3.2"
          width="11.5"
          height="15"
          rx="2.4"
          transform="rotate(8 13.25 10.7)"
          fill="currentColor"
          fillOpacity="0.28"
        />
        {/* Front primary card */}
        <rect
          x="5"
          y="4.5"
          width="11.8"
          height="15.2"
          rx="2.5"
          fill="currentColor"
        />
        {/* Minimalist diamond hearth cut-out inside front card */}
        <path
          d="M10.9 8.6L13.4 12.1L10.9 15.6L8.4 12.1L10.9 8.6Z"
          className="fill-[#ffffff] dark:fill-[#000000]"
        />
      </svg>
    </div>
  );
};
