/**
 * The Axo companion: the cream plush body from Axo's own asset, with the CSS
 * face, headphones and laptop that make it idle, glance and type. Ported from
 * axo-muse `src/components/Mascot.tsx` and `src/companion-avatar.css`.
 */
interface CompanionAvatarProps {
  working?: boolean;
  alive?: boolean;
}

export function CompanionAvatar({
  working = false,
  alive = false,
}: CompanionAvatarProps) {
  return (
    <span
      className={`companion-avatar motion-keep${working ? " working" : ""}${alive ? " alive" : ""}`}
      aria-hidden="true"
    >
      <span className="companion-body" />
      <span className="companion-face">
        <i />
        <i />
        <b />
      </span>
      <span className="companion-headphones" />
      <span className="companion-laptop" />
    </span>
  );
}

interface MascotProps {
  working?: boolean;
  /** Accessible label for the tappable mascot; omit to render it as art. */
  actionsLabel?: string;
  onOpenActions?: () => void;
}

export function Mascot({ working = false }: MascotProps) {
  return (
    <div className="axo-mascot" data-mood={working ? "thinking" : "calm"}>
      <CompanionAvatar alive working={working} />
    </div>
  );
}

interface MascotHomeProps extends MascotProps {
  /** Wordmark under the mascot. */
  brand: string;
  greeting: string;
  subtitle: string;
}

export function MascotHome({
  brand,
  greeting,
  subtitle,
  working = false,
  actionsLabel,
  onOpenActions,
}: MascotHomeProps) {
  const mascot = <Mascot working={working} />;

  return (
    <div className="axo-home">
      {onOpenActions ? (
        <button
          type="button"
          className="axo-mascot-button"
          onClick={onOpenActions}
          aria-label={actionsLabel}
        >
          {mascot}
        </button>
      ) : (
        mascot
      )}
      <span className="axo-mascot-badge">{brand}</span>
      <h1 className="axo-home-title text-contrast">{greeting}</h1>
      <p
        className="axo-home-sub text-text-tertiary"
        data-testid="home-header-subtitle"
      >
        {subtitle}
      </p>
    </div>
  );
}

/** The small companion used in headers and the sidebar wordmark. */
export function CompanionMark({ working = false }: MascotProps) {
  return (
    <span className="axo-header-avatar">
      <CompanionAvatar alive working={working} />
    </span>
  );
}
