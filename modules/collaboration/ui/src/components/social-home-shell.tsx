import {configuredProductHandoff} from '@erpx/platform-runtime-ui/lib/product-hosts';
import { canonicalUiHref } from "@erpx/work-projection-ui/lib/destination-registry";
import { Suspense, type ReactNode } from "react";
import Link from "@erpx/platform-workplace/components/workspace-link";
import { workAttention } from "@erpx/work-projection-ui/lib/work-attention";
import { WorkAttention } from "@erpx/platform-workplace/components/work-attention";
import { StartActions } from "@erpx/work-projection-ui/components/today/start-actions";
import { HomeDay } from "@erpx/work-projection-ui/components/home/home-day";
import { HomeVisualPrototype } from "@erpx/work-projection-ui/components/home/home-visual-prototype";
import { TodayTools, HomePriorities, MobileAttentionCount, MobileAttentionNotice } from "@erpx/collaboration-ui/components/social-home-controls";
import styles from "@erpx/collaboration-ui/components/social.module.css";

export function SocialHomeShell({ base, name, single, sourceOnly=false, calendarEnabled, contextKey, canRequestLegal, children, heading, rail, language = "en" }: {
  base: string; name: string; single: boolean; sourceOnly?:boolean; calendarEnabled: boolean;
  language?: "en" | "th"; heading?: ReactNode; rail?: ReactNode;
  contextKey?: string; canRequestLegal: boolean; children: ReactNode;
}) {
  return (
    <HomeVisualPrototype surface="workspace" compactHero={!single}>
      <div className={`content ${styles.home}`}>
        {heading ?? <header className="beta-heading">
          <div>
            <span className="beta-hero-kicker">
              {sourceOnly?"Included conversation":<>ERPX Apps <span aria-hidden="true">/</span> {language === "th" ? "ฟีด" : "Feed"}</>}
            </span>
            <h1>{single ? "Team conversation" : language === "th" ? "ฟีด" : "Feed"}</h1>
            <p>
              {single
                ? "Follow this conversation."
                : `Good to see you, ${name.split(" ")[0]}. Catch up with your team.`}
            </p>
          </div>
          <div className="beta-hero-art" aria-hidden="true">
            <span className="beta-hero-orbit" />
            <span className="beta-hero-pane beta-hero-pane-back" />
            <span className="beta-hero-pane beta-hero-pane-front" />
          </div>
          {single ? <Link href={sourceOnly?configuredProductHandoff("apps")??"/":canonicalUiHref(`${base}/home`)}>{language === "th" ? "กลับฟีด" : "Back to Feed"}</Link> : null}
        </header>}
        {!single && !rail && <Suspense><MobileAttentionNotice base={base} /></Suspense>}
        <div className={single ? styles.singleLayout : styles.homeLayout}>
          {!single && (rail ?? (
            <TodayTools summary={<><Link href={canonicalUiHref(`${base}/work?view=actions`)}>Needs you <strong>
              <Suspense fallback="…"><MobileAttentionCount /></Suspense></strong></Link>
              {calendarEnabled && <Link href={canonicalUiHref(`${base}/calendar`)}>Calendar</Link>}</>}>
              <Suspense fallback={<WorkAttention base={base} attention={workAttention([])} compact rail loading />}>
                <HomePriorities base={base} />
              </Suspense>
              <div className={styles.railStart}>
                <StartActions base={base} rail canRequestLegal={canRequestLegal} />
              </div>
              <HomeDay key={contextKey ?? base} base={base} enabled={calendarEnabled} />
            </TodayTools>
          ))}
          {children}
        </div>
      </div>
    </HomeVisualPrototype>
  );
}
