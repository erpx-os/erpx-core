use dioxus::prelude::*;

#[component]
pub fn Aurora() -> Element {
    rsx! {
        div { class: "fx-scene", aria_hidden: "true",
            svg {
                view_box: "0 0 1440 240",
                preserve_aspect_ratio: "none",
                defs {
                    linearGradient { id: "sky", x1: "0", y1: "0", x2: "1", y2: "0",
                        stop { offset: "0", stop_color: "#150a30", stop_opacity: "1" }
                        stop { offset: "0.24", stop_color: "#31155e", stop_opacity: "1" }
                        stop { offset: "0.44", stop_color: "#6e2b6a", stop_opacity: "1" }
                        stop { offset: "0.60", stop_color: "#b1445e", stop_opacity: "1" }
                        stop { offset: "0.74", stop_color: "#ee7a55", stop_opacity: "1" }
                        stop { offset: "0.88", stop_color: "#ffab6d", stop_opacity: "1" }
                        stop { offset: "1", stop_color: "#ffd9a0", stop_opacity: "1" }
                    }
                    linearGradient { id: "shade", x1: "0", y1: "0", x2: "1", y2: "0",
                        stop { offset: "0", stop_color: "#0c0620", stop_opacity: "0.6" }
                        stop { offset: "0.45", stop_color: "#0c0620", stop_opacity: "0" }
                    }
                    linearGradient { id: "haze", x1: "0", y1: "0", x2: "0", y2: "1",
                        stop { offset: "0", stop_color: "#e9c9ff", stop_opacity: "0" }
                        stop { offset: "0.75", stop_color: "#e9c9ff", stop_opacity: "0.16" }
                        stop { offset: "1", stop_color: "#e9c9ff", stop_opacity: "0" }
                    }
                    radialGradient { id: "glow",
                        stop { offset: "0", stop_color: "#fff6dd", stop_opacity: "0.95" }
                        stop { offset: "0.4", stop_color: "#ffd9a0", stop_opacity: "0.45" }
                        stop { offset: "1", stop_color: "#ffd9a0", stop_opacity: "0" }
                    }
                    radialGradient { id: "core",
                        stop { offset: "0", stop_color: "#fffaf0", stop_opacity: "1" }
                        stop { offset: "0.7", stop_color: "#ffeec4", stop_opacity: "1" }
                        stop { offset: "1", stop_color: "#ffdc9f", stop_opacity: "1" }
                    }
                    linearGradient { id: "lake", x1: "0", y1: "0", x2: "0", y2: "1",
                        stop { offset: "0", stop_color: "#ffe3b0", stop_opacity: "1" }
                        stop { offset: "0.4", stop_color: "#ffab84", stop_opacity: "1" }
                        stop { offset: "1", stop_color: "#8a558e", stop_opacity: "1" }
                    }
                }
                rect { x: "0", y: "0", width: "1440", height: "240", fill: "url(#sky)" }
                rect { x: "0", y: "0", width: "1440", height: "240", fill: "url(#shade)" }
                circle { cx: "56", cy: "28", r: "1.8", fill: "#fff8ea", opacity: "0.9" }
                circle { cx: "128", cy: "54", r: "1.2", fill: "#fff8ea", opacity: "0.6" }
                circle { cx: "196", cy: "22", r: "1.5", fill: "#fff8ea", opacity: "0.85" }
                circle { cx: "248", cy: "70", r: "1", fill: "#fff8ea", opacity: "0.5" }
                circle { cx: "312", cy: "36", r: "2", fill: "#fff8ea", opacity: "0.95" }
                circle { cx: "368", cy: "84", r: "1.1", fill: "#fff8ea", opacity: "0.55" }
                circle { cx: "424", cy: "30", r: "1.4", fill: "#fff8ea", opacity: "0.8" }
                circle { cx: "472", cy: "62", r: "1", fill: "#fff8ea", opacity: "0.45" }
                circle { cx: "528", cy: "24", r: "1.7", fill: "#fff8ea", opacity: "0.9" }
                circle { cx: "586", cy: "78", r: "1.2", fill: "#fff8ea", opacity: "0.5" }
                circle { cx: "640", cy: "40", r: "1.4", fill: "#fff8ea", opacity: "0.75" }
                circle { cx: "700", cy: "18", r: "1.1", fill: "#fff8ea", opacity: "0.6" }
                circle { cx: "756", cy: "66", r: "1.6", fill: "#fff8ea", opacity: "0.85" }
                circle { cx: "812", cy: "34", r: "1.2", fill: "#fff8ea", opacity: "0.6" }
                circle { cx: "868", cy: "52", r: "1", fill: "#fff8ea", opacity: "0.45" }
                circle { cx: "924", cy: "26", r: "1.3", fill: "#fff8ea", opacity: "0.7" }
                circle { cx: "980", cy: "44", r: "1", fill: "#fff8ea", opacity: "0.4" }
                circle { cx: "104", cy: "102", r: "1.2", fill: "#fff8ea", opacity: "0.6" }
                circle { cx: "286", cy: "110", r: "1.3", fill: "#fff8ea", opacity: "0.55" }
                circle { cx: "452", cy: "104", r: "1.1", fill: "#fff8ea", opacity: "0.5" }
                circle { cx: "618", cy: "112", r: "1.2", fill: "#fff8ea", opacity: "0.5" }
                circle { cx: "790", cy: "102", r: "1", fill: "#fff8ea", opacity: "0.45" }
                circle { cx: "90", cy: "150", r: "1", fill: "#fff8ea", opacity: "0.4" }
                circle { cx: "340", cy: "140", r: "1", fill: "#fff8ea", opacity: "0.4" }
                circle { cx: "560", cy: "140", r: "0.9", fill: "#fff8ea", opacity: "0.35" }
                circle { cx: "720", cy: "130", r: "0.9", fill: "#fff8ea", opacity: "0.35" }
                path { d: "M240 39 L242 46 L249 48 L242 50 L240 57 L238 50 L231 48 L238 46 Z", fill: "#fff8ea", opacity: "0.9" }
                path { d: "M520 51 L521.8 57.2 L528 59 L521.8 60.8 L520 67 L518.2 60.8 L512 59 L518.2 57.2 Z", fill: "#fff8ea", opacity: "0.85" }
                path { d: "M690 86 L691.5 91.5 L697 93 L691.5 94.5 L690 100 L688.5 94.5 L683 93 L688.5 91.5 Z", fill: "#fff8ea", opacity: "0.8" }
                path { d: "M150 83 L151.3 88.7 L157 90 L151.3 91.3 L150 97 L148.7 91.3 L143 90 L148.7 88.7 Z", fill: "#fff8ea", opacity: "0.75" }
                path { d: "M880 77 L881.8 83.2 L888 85 L881.8 86.8 L880 93 L878.2 86.8 L872 85 L878.2 83.2 Z", fill: "#fff8ea", opacity: "0.7" }
                circle { cx: "1080", cy: "128", r: "150", fill: "url(#glow)" }
                circle { cx: "1080", cy: "128", r: "44", fill: "url(#core)" }
                path { d: "M480 84 C560 76 660 76 740 84 C660 92 560 92 480 84 Z", fill: "#ffb9a0", opacity: "0.35" }
                path { d: "M640 108 C730 100 840 100 930 108 C840 116 730 116 640 108 Z", fill: "#ffc4a3", opacity: "0.3" }
                path { d: "M300 118 C370 112 450 112 520 118 C450 124 370 124 300 118 Z", fill: "#e9a8c8", opacity: "0.25" }
                path { d: "M980 150 C1040 144 1120 144 1180 150 C1120 157 1040 157 980 150 Z", fill: "#ffdfc0", opacity: "0.5" }
                path { d: "M1210 62 q6 -5 12 0 q6 -5 12 0", fill: "none", stroke: "#2a1440", stroke_width: "1.6", stroke_linecap: "round", opacity: "0.55" }
                path { d: "M1252 78 q5 -4 10 0 q5 -4 10 0", fill: "none", stroke: "#2a1440", stroke_width: "1.3", stroke_linecap: "round", opacity: "0.45" }
                path { d: "M0 168 L62 132 L98 148 L150 108 L188 128 L236 96 L272 120 L318 104 L356 132 L410 112 L448 136 L502 118 L548 140 L600 124 L650 146 L706 128 L752 148 L806 132 L856 150 L908 136 L958 152 L1010 140 L1060 156 L1112 144 L1168 158 L1224 146 L1276 160 L1332 150 L1384 162 L1440 154 L1440 240 L0 240 Z", fill: "#9a72c4", opacity: "0.45" }
                path { d: "M150 108 L162 120 L155 118 L150 124 L145 118 L139 120 Z", fill: "#fff3e2", opacity: "0.7" }
                path { d: "M236 96 L250 110 L243 108 L238 114 L233 108 L227 110 Z", fill: "#fff3e2", opacity: "0.75" }
                path { d: "M318 104 L330 116 L324 114 L319 120 L314 114 L308 116 Z", fill: "#fff3e2", opacity: "0.65" }
                path { d: "M410 112 L421 122 L415 121 L411 126 L406 121 L401 122 Z", fill: "#fff3e2", opacity: "0.6" }
                rect { x: "0", y: "120", width: "1440", height: "70", fill: "url(#haze)" }
                path { d: "M0 196 L54 160 L96 178 L148 138 L196 162 L250 130 L296 156 L352 138 L404 164 L462 142 L514 166 L570 148 L626 170 L682 152 L738 174 L794 158 L850 176 L906 162 L962 178 L1018 166 L1074 182 L1130 170 L1186 184 L1242 174 L1298 188 L1354 178 L1404 190 L1440 184 L1440 240 L0 240 Z", fill: "#5b2d82", opacity: "0.85" }
                path { d: "M1018 166 L1074 182 L1130 170", fill: "none", stroke: "#ffc9a3", stroke_width: "1.5", opacity: "0.45" }
                path { d: "M0 214 L70 184 L120 198 L178 172 L232 192 L292 176 L348 196 L408 182 L468 200 L528 188 L588 204 L648 192 L708 206 L768 196 L828 208 L888 198 L948 208 L1002 198 L1046 210 L1096 214 L1148 206 L1204 196 L1262 188 L1320 196 L1376 186 L1440 196 L1440 240 L0 240 Z", fill: "#2a1450" }
                path { d: "M0 228 C180 214 340 224 520 218 C720 211 900 222 1080 216 C1220 212 1340 220 1440 214 L1440 240 L0 240 Z", fill: "#1b1038" }
                path { d: "M1062 176 C1084 186 1072 196 1050 204 C1022 214 1038 224 1010 232 C992 237 968 239 946 240 L1196 240 C1172 234 1158 228 1166 218 C1174 208 1152 200 1134 194 C1112 187 1108 182 1114 176 Z", fill: "url(#lake)", opacity: "0.95" }
                path { d: "M1062 176 C1084 186 1072 196 1050 204 C1022 214 1038 224 1010 232", fill: "none", stroke: "#12081f", stroke_width: "2.5", stroke_linecap: "round", opacity: "0.7" }
                path { d: "M1114 176 C1108 182 1112 187 1134 194 C1152 200 1174 208 1166 218 C1158 228 1172 234 1196 240", fill: "none", stroke: "#12081f", stroke_width: "2.5", stroke_linecap: "round", opacity: "0.7" }
                rect { x: "1066", y: "184", width: "36", height: "3", rx: "1.5", fill: "#fff1cf", opacity: "0.85" }
                rect { x: "1052", y: "196", width: "52", height: "3", rx: "1.5", fill: "#fff1cf", opacity: "0.65" }
                rect { x: "1040", y: "208", width: "64", height: "3", rx: "1.5", fill: "#ffe3b3", opacity: "0.5" }
                rect { x: "1024", y: "220", width: "72", height: "3", rx: "1.5", fill: "#ffe3b3", opacity: "0.4" }
                path { d: "M1088 192 L1112 192", stroke: "#fff1cf", stroke_width: "2", stroke_linecap: "round", opacity: "0.6" }
                path { d: "M1062 214 L1090 214", stroke: "#fff1cf", stroke_width: "2", stroke_linecap: "round", opacity: "0.55" }
                path { d: "M1104 206 L1126 206", stroke: "#ffd9a8", stroke_width: "2", stroke_linecap: "round", opacity: "0.5" }
                path { d: "M1004 228 L1032 228", stroke: "#ffe3b3", stroke_width: "2", stroke_linecap: "round", opacity: "0.45" }
                path { d: "M1120 224 L1148 224", stroke: "#ffd9a8", stroke_width: "2", stroke_linecap: "round", opacity: "0.4" }
                path { d: "M0 -64 L3.5 -48 L6 -48 L2 -38 L8 -38 L3 -27 L10 -27 L4 -15 L12 -15 L2 -4 L2 0 L-2 0 L-2 -4 L-12 -15 L-4 -15 L-10 -27 L-3 -27 L-8 -38 L-2 -38 L-6 -48 L-3.5 -48 Z", fill: "#170a2e", transform: "translate(84 216) scale(0.4)" }
                path { d: "M0 -64 L3.5 -48 L6 -48 L2 -38 L8 -38 L3 -27 L10 -27 L4 -15 L12 -15 L2 -4 L2 0 L-2 0 L-2 -4 L-12 -15 L-4 -15 L-10 -27 L-3 -27 L-8 -38 L-2 -38 L-6 -48 L-3.5 -48 Z", fill: "#170a2e", transform: "translate(140 222) scale(0.32)" }
                path { d: "M0 -64 L3.5 -48 L6 -48 L2 -38 L8 -38 L3 -27 L10 -27 L4 -15 L12 -15 L2 -4 L2 0 L-2 0 L-2 -4 L-12 -15 L-4 -15 L-10 -27 L-3 -27 L-8 -38 L-2 -38 L-6 -48 L-3.5 -48 Z", fill: "#170a2e", transform: "translate(1180 214) scale(0.38)" }
                path { d: "M0 -64 L3.5 -48 L6 -48 L2 -38 L8 -38 L3 -27 L10 -27 L4 -15 L12 -15 L2 -4 L2 0 L-2 0 L-2 -4 L-12 -15 L-4 -15 L-10 -27 L-3 -27 L-8 -38 L-2 -38 L-6 -48 L-3.5 -48 Z", fill: "#170a2e", transform: "translate(1280 206) scale(0.45)" }
                path { d: "M0 -64 L3.5 -48 L6 -48 L2 -38 L8 -38 L3 -27 L10 -27 L4 -15 L12 -15 L2 -4 L2 0 L-2 0 L-2 -4 L-12 -15 L-4 -15 L-10 -27 L-3 -27 L-8 -38 L-2 -38 L-6 -48 L-3.5 -48 Z", fill: "#170a2e", transform: "translate(1345 200) scale(0.55)" }
                path { d: "M0 -64 L3.5 -48 L6 -48 L2 -38 L8 -38 L3 -27 L10 -27 L4 -15 L12 -15 L2 -4 L2 0 L-2 0 L-2 -4 L-12 -15 L-4 -15 L-10 -27 L-3 -27 L-8 -38 L-2 -38 L-6 -48 L-3.5 -48 Z", fill: "#170a2e", transform: "translate(1405 206) scale(0.4)" }
                path { d: "M0 -64 L3.5 -48 L6 -48 L2 -38 L8 -38 L3 -27 L10 -27 L4 -15 L12 -15 L2 -4 L2 0 L-2 0 L-2 -4 L-12 -15 L-4 -15 L-10 -27 L-3 -27 L-8 -38 L-2 -38 L-6 -48 L-3.5 -48 Z", fill: "#0a0518", transform: "translate(1198 234) scale(0.55)" }
                path { d: "M0 -64 L3.5 -48 L6 -48 L2 -38 L8 -38 L3 -27 L10 -27 L4 -15 L12 -15 L2 -4 L2 0 L-2 0 L-2 -4 L-12 -15 L-4 -15 L-10 -27 L-3 -27 L-8 -38 L-2 -38 L-6 -48 L-3.5 -48 Z", fill: "#0a0518", transform: "translate(1248 238) scale(0.6)" }
                path { d: "M0 -64 L3.5 -48 L6 -48 L2 -38 L8 -38 L3 -27 L10 -27 L4 -15 L12 -15 L2 -4 L2 0 L-2 0 L-2 -4 L-12 -15 L-4 -15 L-10 -27 L-3 -27 L-8 -38 L-2 -38 L-6 -48 L-3.5 -48 Z", fill: "#0a0518", transform: "translate(1308 240) scale(0.75)" }
                path { d: "M0 -64 L3.5 -48 L6 -48 L2 -38 L8 -38 L3 -27 L10 -27 L4 -15 L12 -15 L2 -4 L2 0 L-2 0 L-2 -4 L-12 -15 L-4 -15 L-10 -27 L-3 -27 L-8 -38 L-2 -38 L-6 -48 L-3.5 -48 Z", fill: "#0a0518", transform: "translate(1368 240) scale(1.05)" }
                path { d: "M0 -64 L3.5 -48 L6 -48 L2 -38 L8 -38 L3 -27 L10 -27 L4 -15 L12 -15 L2 -4 L2 0 L-2 0 L-2 -4 L-12 -15 L-4 -15 L-10 -27 L-3 -27 L-8 -38 L-2 -38 L-6 -48 L-3.5 -48 Z", fill: "#0a0518", transform: "translate(1412 240) scale(0.85)" }
            }
        }
    }
}

#[component]
pub fn LoadingState(label: String, detail: Option<String>) -> Element {
    rsx! {
        div { class: "fx-empty", role: "status", aria_live: "polite", aria_busy: "true",
            p { class: "fx-empty-title", "{label}" }
            if let Some(detail) = detail.as_deref() {
                p { class: "fx-muted", "{detail}" }
            }
        }
    }
}

#[component]
pub fn EmptyState(
    title: String,
    detail: Option<String>,
    action_label: Option<String>,
    on_action: Option<EventHandler<MouseEvent>>,
) -> Element {
    rsx! {
        div { class: "fx-empty",
            p { class: "fx-empty-title", "{title}" }
            if let Some(detail) = detail.as_deref() {
                p { class: "fx-muted", "{detail}" }
            }
            if let (Some(text), Some(handler)) = (action_label.as_deref(), on_action.as_ref()) {
                button { class: "fx-btn fx-btn-ghost", r#type: "button", onclick: handler.clone(), "{text}" }
            }
        }
    }
}

#[component]
pub fn RetryState(
    title: String,
    message: String,
    retry_label: String,
    on_retry: Option<EventHandler<MouseEvent>>,
    busy: bool,
) -> Element {
    let label = if busy { "Retrying…" } else { retry_label.as_str() };
    let armed = if busy { "true" } else { "false" };
    rsx! {
        div { class: "fx-empty", aria_busy: "{armed}",
            p { class: "fx-empty-title", "{title}" }
            p { class: "fx-error", role: "alert", "{message}" }
            if let Some(handler) = on_retry.as_ref() {
                button { class: "fx-btn fx-btn-primary", r#type: "button", disabled: busy, onclick: handler.clone(), "{label}" }
            }
        }
    }
}
