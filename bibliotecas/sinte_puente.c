// FluidSynth para bibliotecas/sinte.pacto: un sintetizador General MIDI con el banco de sonidos del sistema. Cada canal
// MIDI sale por su lado, para poder dibujarlo, y aquí se juntan.
#include <fluidsynth.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

enum { TROZO = 64, CANALES = 16 };

typedef struct PactoSinte {
    fluid_settings_t *ajustes;
    fluid_synth_t *s;
    float izq[CANALES][TROZO], der[CANALES][TROZO], fx[4][TROZO];
    float ultimo[CANALES];
} PactoSinte;

void pacto_sinte_cierra(PactoSinte *p) {
    if (!p) return;
    if (p->s) delete_fluid_synth(p->s);
    if (p->ajustes) delete_fluid_settings(p->ajustes);
    free(p);
}

// Los sitios donde las distribuciones ponen sus bancos.
static const char *const bancos[] = {
    "/usr/share/soundfonts/default.sf2", "/usr/share/soundfonts/FluidR3_GM.sf2", "/usr/share/sounds/sf2/default-GM.sf2",
    "/usr/share/sounds/sf2/FluidR3_GM.sf2", "/usr/share/soundfonts/FluidR3_GM2-2.sf2", "/usr/share/sounds/sf2/TimGM6mb.sf2",
    "/usr/share/soundfonts/GeneralUser.sf2", "/usr/share/soundfonts/default.sf3", "/usr/share/sounds/sf3/default-GM.sf3",
};

PactoSinte *pacto_sinte_abre(int32_t frecuencia) {
    // Sin esto escribe avisos en la terminal por cada nota rara.
    fluid_set_log_function(FLUID_WARN, NULL, NULL);
    fluid_set_log_function(FLUID_ERR, NULL, NULL);
    // El sonido lo saca el programa: que no busque tarjetas, que tarda y llena la terminal.
    const char *ninguno[] = { NULL };
    fluid_audio_driver_register(ninguno);
    PactoSinte *p = calloc(1, sizeof *p);
    if (!p) return NULL;
    p->ajustes = new_fluid_settings();
    if (p->ajustes) {
        fluid_settings_setnum(p->ajustes, "synth.sample-rate", frecuencia);
        fluid_settings_setint(p->ajustes, "synth.audio-channels", CANALES);
        fluid_settings_setint(p->ajustes, "synth.audio-groups", CANALES);
        fluid_settings_setint(p->ajustes, "synth.dynamic-sample-loading", 1);
        fluid_settings_setint(p->ajustes, "synth.device-id", 16);
        fluid_settings_setnum(p->ajustes, "synth.gain", 0.6);
        p->s = new_fluid_synth(p->ajustes);
    }
    int bien = 0;
    for (size_t i = 0; p->s && !bien && i < sizeof bancos / sizeof *bancos; i++)
        if (fluid_is_soundfont(bancos[i])) bien = fluid_synth_sfload(p->s, bancos[i], 1) != FLUID_FAILED;
    if (!bien) { pacto_sinte_cierra(p); return NULL; }
    return p;
}

void pacto_sinte_manda(PactoSinte *p, int32_t estado, int32_t a, int32_t b) {
    int c = estado & 15;
    a &= 127; b &= 127;
    switch (estado & 0xF0) {
    case 0x80: fluid_synth_noteoff(p->s, c, a); break;
    case 0x90: if (b) fluid_synth_noteon(p->s, c, a, b); else fluid_synth_noteoff(p->s, c, a); break;
    case 0xA0: fluid_synth_key_pressure(p->s, c, a, b); break;
    case 0xB0: fluid_synth_cc(p->s, c, a, b); break;
    case 0xC0: fluid_synth_program_change(p->s, c, a); break;
    case 0xD0: fluid_synth_channel_pressure(p->s, c, a); break;
    case 0xE0: fluid_synth_pitch_bend(p->s, c, a | b << 7); break;
    }
}

// Un mensaje largo, sin el F0 del principio ni el F7 del final.
void pacto_sinte_largo(PactoSinte *p, const uint8_t *d, uint64_t n) {
    if (n && n < 4096) fluid_synth_sysex(p->s, (const char *)d, (int)n, NULL, NULL, NULL, 0);
}

// Suma n instantes, estéreo, a partir de sale[desde * 2].
bool pacto_sinte_suena(PactoSinte *p, float *sale, uint64_t desde, uint64_t n, float fuerza) {
    sale += desde * 2;
    while (n) {
        int k = n > TROZO ? TROZO : (int)n;
        float *seco[CANALES * 2], *fx[4];
        for (int c = 0; c < CANALES; c++) {
            seco[c * 2] = p->izq[c]; seco[c * 2 + 1] = p->der[c];
            memset(p->izq[c], 0, sizeof p->izq[c]); memset(p->der[c], 0, sizeof p->der[c]);
        }
        for (int c = 0; c < 4; c++) { fx[c] = p->fx[c]; memset(fx[c], 0, sizeof p->fx[c]); }
        if (fluid_synth_process(p->s, k, 4, fx, CANALES * 2, seco) != FLUID_OK) return false;
        for (int i = 0; i < k; i++) {
            float l = p->fx[0][i] + p->fx[2][i], r = p->fx[1][i] + p->fx[3][i];
            for (int c = 0; c < CANALES; c++) { l += p->izq[c][i]; r += p->der[c][i]; }
            *sale++ += l * fuerza; *sale++ += r * fuerza;
        }
        for (int c = 0; c < CANALES; c++) p->ultimo[c] = p->izq[c][k - 1] + p->der[c][k - 1];
        n -= (uint64_t)k;
    }
    return true;
}

float pacto_sinte_asoma(PactoSinte *p, int32_t canal) { return p->ultimo[canal & 15]; }
