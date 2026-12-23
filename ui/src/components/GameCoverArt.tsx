import { useEffect, useState } from 'react';
import type { GameEntry } from '../types';

interface GameCoverArtProps {
  game: GameEntry;
  artRevision?: number;
  className?: string;
  heroZoom?: boolean;
}

function MotifArtwork({ motif }: { motif: GameEntry['fallbackMotif'] }) {
  switch (motif) {
    case 'ocean':
      return (
        <svg viewBox="0 0 400 260" className="h-full w-full opacity-35" aria-hidden="true">
          <path d="M0 190 Q100 155 200 190 T400 190 L400 260 L0 260 Z" fill="rgba(255,255,255,0.22)" />
          <path d="M0 218 Q100 192 200 218 T400 218 L400 260 L0 260 Z" fill="rgba(255,255,255,0.16)" />
          <path d="M210 165 L210 72 L275 148 Z" fill="rgba(255,255,255,0.42)" />
          <path d="M168 168 Q210 185 268 168 L254 182 Q210 192 178 182 Z" fill="rgba(255,255,255,0.34)" />
          <circle cx="96" cy="64" r="24" fill="rgba(253,224,71,0.45)" />
        </svg>
      );
    case 'castle':
      return (
        <svg viewBox="0 0 400 260" className="h-full w-full opacity-35" aria-hidden="true">
          <circle cx="300" cy="66" r="28" fill="rgba(245,158,11,0.38)" />
          <path d="M0 205 L95 145 L165 182 L250 112 L330 162 L400 135 L400 260 L0 260 Z" fill="rgba(15,23,42,0.55)" />
          <path d="M172 178 L172 98 L188 82 L204 98 L204 178 Z M214 178 L214 114 L228 100 L242 114 L242 178 Z" fill="rgba(255,255,255,0.28)" />
        </svg>
      );
    case 'island':
      return (
        <svg viewBox="0 0 400 260" className="h-full w-full opacity-35" aria-hidden="true">
          <circle cx="315" cy="58" r="30" fill="rgba(250,204,21,0.48)" />
          <path d="M65 200 Q195 132 335 200 Z" fill="rgba(255,255,255,0.24)" />
          <path d="M0 200 Q100 186 200 200 T400 200 L400 260 L0 260 Z" fill="rgba(255,255,255,0.2)" />
        </svg>
      );
    case 'forest':
      return (
        <svg viewBox="0 0 400 260" className="h-full w-full opacity-35" aria-hidden="true">
          <polygon points="85,205 125,88 165,205" fill="rgba(255,255,255,0.2)" />
          <polygon points="155,205 205,66 255,205" fill="rgba(255,255,255,0.28)" />
          <polygon points="235,205 280,96 325,205" fill="rgba(255,255,255,0.18)" />
          <circle cx="205" cy="48" r="14" fill="rgba(250,204,21,0.42)" />
        </svg>
      );
    case 'origami':
      return (
        <svg viewBox="0 0 400 260" className="h-full w-full opacity-35" aria-hidden="true">
          <polygon points="90,190 190,60 220,165" fill="rgba(255,255,255,0.28)" />
          <polygon points="190,60 310,120 220,165" fill="rgba(253,224,71,0.34)" />
          <polygon points="220,165 310,120 280,215" fill="rgba(255,255,255,0.2)" />
        </svg>
      );
    case 'nebula':
    default:
      return (
        <svg viewBox="0 0 400 260" className="h-full w-full opacity-40" aria-hidden="true">
          <circle cx="195" cy="128" r="62" fill="none" stroke="rgba(45,212,191,0.42)" strokeWidth="2" />
          <circle cx="195" cy="128" r="34" fill="rgba(56,189,248,0.22)" />
          <circle cx="92" cy="64" r="3" fill="#fff" />
          <circle cx="308" cy="82" r="2.5" fill="#fff" />
          <circle cx="272" cy="184" r="3" fill="#fff" />
          <circle cx="118" cy="176" r="2" fill="#fff" />
        </svg>
      );
  }
}

export function GameCoverArt({
  game,
  artRevision = 0,
  className = '',
  heroZoom = false,
}: GameCoverArtProps) {
  const baseUrl = game.artUrl || `/api/art/${encodeURIComponent(game.id)}`;
  const srcUrl = artRevision > 0 ? `${baseUrl}?v=${artRevision}` : baseUrl;

  const [imgFailed, setImgFailed] = useState(false);
  const [imgLoaded, setImgLoaded] = useState(false);

  useEffect(() => {
    setImgFailed(false);
    setImgLoaded(false);
  }, [srcUrl]);

  const [c1, c2, c3] = game.fallbackGradient;

  return (
    <div
      className={`relative overflow-hidden select-none ${className}`}
      style={{
        background: `radial-gradient(circle at 22% 18%, ${c3} 0%, ${c2} 46%, ${c1} 100%)`,
      }}
    >
      <div className="absolute inset-0">
        <MotifArtwork motif={game.fallbackMotif} />
      </div>

      {!imgLoaded && !imgFailed && <div className="absolute inset-0 gx-shimmer bg-white/[0.03]" />}

      {!imgFailed && (
        <img
          src={srcUrl}
          alt={`${game.title} cover art`}
          loading="lazy"
          onLoad={() => setImgLoaded(true)}
          onError={() => setImgFailed(true)}
          className={`absolute inset-0 h-full w-full object-cover transition-all duration-500 ${
            imgLoaded ? 'opacity-100' : 'opacity-0'
          } ${heroZoom ? 'gx-hero-zoom' : 'group-hover:scale-[1.04]'}`}
        />
      )}

      {/* Subtle contrast scrim */}
      <div className="pointer-events-none absolute inset-0 bg-gradient-to-t from-[#05080f]/90 via-[#05080f]/20 to-[#05080f]/30" />
    </div>
  );
}
