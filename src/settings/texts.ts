// The fixed Italian texts of the settings window and of the first-run guide. Health advice is not
// here: it lives in guidelines.toml (the sources section reads it from the backend).

export const DISCLAIMER = "Buddy offre consigli generali di benessere, non è un dispositivo medico e non sostituisce il parere di un medico.";

/** The privacy promise, in plain words (shown in the guide and, shortened, in the settings). */
export const PRIVACY_PROMISE = [
  "Buddy lavora solo sul tuo PC: non ha account, non manda dati a nessuno e non usa internet. L'unica eccezione è un link delle fonti, e solo se lo clicchi tu.",
  "La camera è spenta finché non la accendi tu, e si accende solo nella modalità che scegli. Quando è accesa lo vedi dalla luce della webcam (se ce l'ha) e dall'icona della fotocamera di Windows vicino all'orologio.",
  "Buddy non salva mai foto né video: guarda un fotogramma, ne ricava qualche numero (per esempio se sei curvo) e lo scarta subito.",
];

/** What the user must know about the camera; shown next to the camera choice. */
export const CAMERA_FACTS = [
  "Non salvo mai immagini: guardo un fotogramma, ne ricavo qualche numero e lo scarto.",
  "La prima volta Windows ti chiede il permesso per la camera: è normale.",
  "Per fermarla basta togliere il consenso qui sopra. Puoi anche negarle l'accesso da Impostazioni di Windows > Privacy e sicurezza > Fotocamera.",
];

export const CAMERA_MODES: { value: "off" | "sometimes" | "always"; label: string; help: string }[] = [
  { value: "off", label: "Spenta", help: "Promemoria solo a tempo e in base a quello che fai al PC." },
  { value: "sometimes", label: "Ogni tanto", help: "Ogni 10-30 minuti si accende per una decina di secondi, poi si spegne. Dopo un promemoria dell'acqua guarda un minuto e mezzo se bevi." },
  { value: "always", label: "Sempre attiva", help: "Controllo continuo, 1-2 fotogrammi al secondo: ti vedo bere anche senza promemoria. Usa più CPU." },
];

export const STRICT_MODE_HELP =
  "Quando è ora di muoverti copro tutti gli schermi con un esercizio di stretching. Non blocco mai il PC: Alt+Tab e Gestione attività funzionano, e per uscire basta tenere premuto Esc per 3 secondi.";

export const CALL_APPS_HELP = "Quando una di queste app è in primo piano ti mostro solo il fumetto, senza animazioni. Basta un pezzo del nome, uno per riga.";

export const PAUSE_HELP = "Per fermare Buddy usa l'icona nella barra delle applicazioni (vicino all'orologio): Pausa / Riprendi.";
