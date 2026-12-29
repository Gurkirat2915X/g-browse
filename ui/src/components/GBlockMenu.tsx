import { GBlockIcon } from "./GBlockIcon";

interface GBlockMenuProps {
  enabled: boolean;
  count: number;
  host: string;
  rulesCount: number;
  onToggleSite: () => void;
  onReload: () => void;
  onEditFilters: () => void;
  onClose: () => void;
}

export function GBlockMenu(props: GBlockMenuProps) {
  const pillClass = () => ({ "gb-pill": true, off: !props.enabled });
  const pillText = () => (props.enabled ? "ON" : "OFF");

  return (
    <div
      class="gblock-panel-wrap"
      onClick={(e) => {
        if (e.target === e.currentTarget) props.onClose();
      }}
    >
      <div class="gblock-panel">
        <div class="gb-head">
          <div class="gb-brand">
            <GBlockIcon class={`gb-brand-icon${props.enabled ? "" : " off"}`} />
            <div class="gb-brand-text">
              <span class="gb-title">
                {props.enabled ? "G-block is UP" : "G-block is DOWN"}
              </span>
              <span class="gb-host">{props.host || "this site"}</span>
            </div>
          </div>
          <button
            type="button"
            classList={{ "gb-switch": true, off: !props.enabled }}
            title="Toggle G-block for this site"
            onClick={props.onToggleSite}
          />
        </div>

        <div class="gb-stats">
          <span class="gb-stat-label">Trackers &amp; ads blocked</span>
          <span class="gb-stat-value">{props.count}</span>
        </div>

        <div class="gb-rows">
          <div class="gb-row">
            <span>Network blocking</span>
            <span classList={pillClass()}>{pillText()}</span>
          </div>
          <div class="gb-row">
            <span>Cosmetic CSS filter</span>
            <span classList={pillClass()}>{pillText()}</span>
          </div>
          <div class="gb-row">
            <span>Scriptlet shield</span>
            <span classList={pillClass()}>{pillText()}</span>
          </div>
          <div class="gb-row">
            <span>Active rules</span>
            <span class="gb-rules-val">{props.rulesCount > 0 ? props.rulesCount : "—"}</span>
          </div>
        </div>

        <div class="gb-foot">
          <button type="button" class="gb-foot-btn" onClick={props.onReload}>
            Reload
          </button>
          <button type="button" class="gb-foot-btn" onClick={props.onEditFilters}>
            Edit filters
          </button>
        </div>
      </div>
    </div>
  );
}
