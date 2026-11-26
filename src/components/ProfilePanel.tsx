import QuickUnlockCard from "./QuickUnlockCard";
import FolderCopyCard from "./FolderCopyCard";
import { IS_MOBILE } from "../util/platform";
import { useT } from "../i18n";

// Everything about the OPEN profile, in one screen.
type Props = {
  profile: string | null;
};

export default function ProfilePanel({ profile }: Props) {
  const t = useT();

  const card = "bg-zinc-900/40 border border-white/5 rounded-xl p-4 space-y-3";
  const label = "text-[12px] font-semibold text-zinc-500";

  return (
    <div className="flex-1 flex flex-col p-4 sm:p-8 space-y-5 animate-in overflow-y-auto custom-scrollbar">
      <header className="flex flex-col sm:flex-row sm:justify-between sm:items-center gap-3 border-b border-zinc-700 pb-5 sm:pb-6 shrink-0">
        <div className="min-w-0">
          <div className="flex items-center gap-2 min-w-0">
            <h2 className="text-[18px] sm:text-[22px] font-bold text-white tracking-tight truncate">
              {profile ?? "—"}
            </h2>
          </div>
          <p className="hidden sm:block text-[13px] text-zinc-400">
            {t("This profile lives only on your devices.")}
          </p>
        </div>
      </header>

      {/* ---- Quick unlock on this device (#166) ---- */}
      {profile && <QuickUnlockCard profile={profile} card={card} label={label} />}

      {/* ---- A copy in a folder, on a computer (#319) ---- */}
      {profile && !IS_MOBILE && <FolderCopyCard profile={profile} card={card} label={label} />}
    </div>
  );
}
