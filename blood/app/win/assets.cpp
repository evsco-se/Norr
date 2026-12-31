// The pages and scripts that Norr has of its own. They are the same files as in the Rust version.
#include "shim.h"

#pragma clang diagnostic ignored "-Wc23-extensions"

static const uint8_t file0[] = {
#embed "../../../assets/start.html"
};
static const uint8_t file1[] = {
#embed "../../../assets/start.css"
};
static const uint8_t file2[] = {
#embed "../../../assets/start.js"
};
static const uint8_t file3[] = {
#embed "../../../assets/start-i18n.json"
};
static const uint8_t file4[] = {
#embed "../../../assets/pages.html"
};
static const uint8_t file5[] = {
#embed "../../../assets/pages.js"
};
static const uint8_t file6[] = {
#embed "../../../assets/pages-i18n.json"
};
static const uint8_t file7[] = {
#embed "../../../assets/menus.js"
};
static const uint8_t file8[] = {
#embed "../../../assets/menus-i18n.json"
};
static const uint8_t file9[] = {
#embed "../../../assets/interface.js"
};
static const uint8_t file10[] = {
#embed "../../../assets/light.css"
};
static const uint8_t file11[] = {
#embed "../../../assets/native.json"
};
static const uint8_t file12[] = {
#embed "../../../assets/errors-i18n.json"
};
static const uint8_t file13[] = {
#embed "../../../assets/panel.html"
};
static const uint8_t file14[] = {
#embed "../../../assets/scripts.js"
};
static const uint8_t assistant_page[] = {
#embed "../../../assets/assistant-page.js"
};
static const uint8_t instruction_common[] = {
#embed "../../../skills/norr-webbskript/SKILL.md"
};
static const uint8_t instruction_steps[] = {
#embed "../../../skills/norr-webbskript/references/steg.md"
};
static const uint8_t instruction_code[] = {
#embed "../../../skills/norr-webbskript/references/javascript.md"
};
static const uint8_t fill_js[] = {
#embed "../../../assets/fill.js"
};
static const uint8_t file15[] = {
#embed "../../../assets/vault.js"
};
static const uint8_t file16[] = {
#embed "../../../assets/code.js"
};
static const uint8_t file17[] = {
#embed "../../../assets/code.css"
};
static const uint8_t file18[] = {
#embed "../../../assets/code-ai.js"
};
static const uint8_t file19[] = {
#embed "../../../assets/code-blocks.js"
};
static const uint8_t file20[] = {
#embed "../../../assets/code-complete.js"
};
static const uint8_t file21[] = {
#embed "../../../assets/code-functions.js"
};
static const uint8_t file22[] = {
#embed "../../../assets/code-help.js"
};
static const uint8_t file23[] = {
#embed "../../../assets/code-inspect.js"
};
static const uint8_t file24[] = {
#embed "../../../assets/code-worker.js"
};
static const uint8_t file25[] = {
#embed "../../../assets/assistant.js"
};
static const uint8_t file26[] = {
#embed "../../../assets/chat.css"
};
static const uint8_t file27[] = {
#embed "../../../assets/chat-message.js"
};
static const uint8_t file28[] = {
#embed "../../../assets/chat-providers.js"
};
static const uint8_t file29[] = {
#embed "../../../assets/local-models.css"
};
static const uint8_t file30[] = {
#embed "../../../assets/local-models.js"
};
static const uint8_t file31[] = {
#embed "../../../assets/studio-i18n.json"
};
static const uint8_t file32[] = {
#embed "../../../assets/blocks-i18n.json"
};
static const uint8_t file33[] = {
#embed "../../../assets/functions-i18n.json"
};
static const uint8_t file34[] = {
#embed "../../../assets/help-i18n.json"
};
static const uint8_t file35[] = {
#embed "../../../assets/chat-i18n.json"
};
static const uint8_t file36[] = {
#embed "../../../assets/code-page.js"
};
static const uint8_t file37[] = {
#embed "../../../assets/code-overlay-state.js"
};
static const uint8_t file38[] = {
#embed "../../../assets/run-steps.js"
};
static const uint8_t file39[] = {
#embed "../../../assets/script-elements.js"
};
static const uint8_t file40[] = {
#embed "../../../assets/script-tools.js"
};
static const uint8_t file41[] = {
#embed "../../../assets/picker.js"
};
static const uint8_t file42[] = {
#embed "../../../assets/activity.js"
};
static const uint8_t file43[] = {
#embed "../../../assets/ad-scan.js"
};
static const uint8_t file44[] = {
#embed "../../../assets/cookies.js"
};
static const uint8_t file45[] = {
#embed "../../../assets/media.js"
};
static const uint8_t file46[] = {
#embed "../../../assets/youtube-data.js"
};
static const uint8_t file47[] = {
#embed "../../../assets/youtube-player.js"
};
static const uint8_t file48[] = {
#embed "../../../LICENSE"
};
static const uint8_t file49[] = {
#embed "../../../THIRD-PARTY.txt"
};
static const uint8_t file50[] = {
#embed "../../../filters/CC-BY-SA-3.0.txt"
};
static const uint8_t file51[] = {
#embed "../../../filters/MPL-2.0.txt"
};
static const uint8_t file52[] = {
#embed "../../norr/data/public_suffix_list.txt"
};

static const struct {
    const char *name;
    const uint8_t *data;
    size_t size;
} FILES[] = {
    {"start.html", file0, sizeof file0},
    {"start.css", file1, sizeof file1},
    {"start.js", file2, sizeof file2},
    {"start-i18n.json", file3, sizeof file3},
    {"pages.html", file4, sizeof file4},
    {"pages.js", file5, sizeof file5},
    {"pages-i18n.json", file6, sizeof file6},
    {"menus.js", file7, sizeof file7},
    {"menus-i18n.json", file8, sizeof file8},
    {"interface.js", file9, sizeof file9},
    {"light.css", file10, sizeof file10},
    {"native.json", file11, sizeof file11},
    {"errors-i18n.json", file12, sizeof file12},
    {"panel.html", file13, sizeof file13},
    {"scripts.js", file14, sizeof file14},
    {"assistant-page.js", assistant_page, sizeof assistant_page},
    {"SKILL.md", instruction_common, sizeof instruction_common},
    {"steg.md", instruction_steps, sizeof instruction_steps},
    {"javascript.md", instruction_code, sizeof instruction_code},
    {"fill.js", fill_js, sizeof fill_js},
    {"vault.js", file15, sizeof file15},
    {"code.js", file16, sizeof file16},
    {"code.css", file17, sizeof file17},
    {"code-ai.js", file18, sizeof file18},
    {"code-blocks.js", file19, sizeof file19},
    {"code-complete.js", file20, sizeof file20},
    {"code-functions.js", file21, sizeof file21},
    {"code-help.js", file22, sizeof file22},
    {"code-inspect.js", file23, sizeof file23},
    {"code-worker.js", file24, sizeof file24},
    {"assistant.js", file25, sizeof file25},
    {"chat.css", file26, sizeof file26},
    {"chat-message.js", file27, sizeof file27},
    {"chat-providers.js", file28, sizeof file28},
    {"local-models.css", file29, sizeof file29},
    {"local-models.js", file30, sizeof file30},
    {"studio-i18n.json", file31, sizeof file31},
    {"blocks-i18n.json", file32, sizeof file32},
    {"functions-i18n.json", file33, sizeof file33},
    {"help-i18n.json", file34, sizeof file34},
    {"chat-i18n.json", file35, sizeof file35},
    {"code-page.js", file36, sizeof file36},
    {"code-overlay-state.js", file37, sizeof file37},
    {"run-steps.js", file38, sizeof file38},
    {"script-elements.js", file39, sizeof file39},
    {"script-tools.js", file40, sizeof file40},
    {"picker.js", file41, sizeof file41},
    {"activity.js", file42, sizeof file42},
    {"ad-scan.js", file43, sizeof file43},
    {"cookies.js", file44, sizeof file44},
    {"media.js", file45, sizeof file45},
    {"youtube-data.js", file46, sizeof file46},
    {"youtube-player.js", file47, sizeof file47},
    {"LICENSE", file48, sizeof file48},
    {"THIRD-PARTY.txt", file49, sizeof file49},
    {"CC-BY-SA-3.0.txt", file50, sizeof file50},
    {"MPL-2.0.txt", file51, sizeof file51},
    {"public_suffix_list.txt", file52, sizeof file52},
};

// Gives the size of a file, and copies it when there is room for all of it. 0 when there is no such file.
extern "C" uint64_t nw_asset(const uint8_t *name, size_t len, uint8_t *out, size_t room) {
    std::string wanted((const char *)name, len);
    for (auto &file : FILES) {
        if (wanted != file.name) continue;
        if (file.size <= room) memcpy(out, file.data, file.size);
        return file.size;
    }
    return 0;
}
