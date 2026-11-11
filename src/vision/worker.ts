// The vision worker: receives frames as ImageBitmap, runs the pose and face models, closes each
// bitmap right after inference and answers with numbers only. It is a *classic* worker on purpose:
// MediaPipe's wasm loader sets a global that only `importScripts` can see, so a module worker
// fails with "ModuleFactory not set". For the same reason this file has no `import`s: a classic
// worker cannot have any, so the types below are written out and the MediaPipe code is pulled in
// with `importScripts` from the URLs the page passes in.

// The worker scope has no DOM typings in this project, so the few members used are declared here.
declare function importScripts(...urls: string[]): void;
// (`self` already exists as a global in the DOM typings, so it is re-typed through `scope` below.)
interface Point {
  x: number;
  y: number;
}
// The pose model answers with `landmarks`, the face model with `faceLandmarks`.
interface Task<Result> {
  createFromOptions(
    fileset: { wasmLoaderPath: string; wasmBinaryPath: string },
    options: { baseOptions: { modelAssetPath: string; delegate: "CPU" }; runningMode: "IMAGE"; minFaceDetectionConfidence?: number; minFacePresenceConfidence?: number },
  ): Promise<{ detect(image: ImageBitmap): Result }>;
}
type PoseResult = { landmarks: (Point & { visibility?: number })[][] };
type FaceResult = { faceLandmarks: Point[][] };
// The object detector answers with boxes in pixels and their best label.
type ObjectResult = { detections: { categories: { categoryName: string; score: number }[]; boundingBox?: { originX: number; originY: number; width: number; height: number } }[] };
interface ObjectTask {
  createFromOptions(
    fileset: { wasmLoaderPath: string; wasmBinaryPath: string },
    options: { baseOptions: { modelAssetPath: string; delegate: "CPU" }; runningMode: "IMAGE"; scoreThreshold: number; maxResults: number; categoryAllowlist: string[] },
  ): Promise<{ detect(image: ImageBitmap): ObjectResult }>;
}
// The image classifier answers with labels (ImageNet names) and their scores, best first.
type ClassResult = { classifications: { categories: { categoryName: string; score: number }[] }[] };
interface ClassTask {
  createFromOptions(
    fileset: { wasmLoaderPath: string; wasmBinaryPath: string },
    options: { baseOptions: { modelAssetPath: string; delegate: "CPU" }; runningMode: "IMAGE"; scoreThreshold: number },
  ): Promise<{ classify(image: ImageBitmap): ClassResult }>;
}
declare const Vision: { PoseLandmarker: Task<PoseResult>; FaceLandmarker: Task<FaceResult>; ObjectDetector: ObjectTask; ImageClassifier: ClassTask };

interface Metrics {
  present: boolean;
  eyeDistance: number | null;
  headWidth: number | null;
  shoulderWidth: number | null;
  shoulderTiltDeg: number | null;
  neckRatio: number | null;
  handRaised?: boolean;
  points?: { pose: Point[] | null; face: Point[] | null };
  drink?: {
    aspect: number;
    mouth: Point | null;
    headWidth: number | null;
    wrists: Point[];
    shoulderY: number | null;
    handUp: boolean;
    vessel: number | null;
    objects: { label: string; score: number; x: number; y: number; w: number; h: number }[];
  };
}

const scope = self as unknown as {
  onmessage: ((event: { data: unknown }) => void) | null;
  postMessage(message: unknown): void;
};

/**
 * The worker may talk to its own origin only. A classic worker script gets no CSP from Tauri (Tauri
 * sets one on HTML responses only), so this is enforced here: fetch, XMLHttpRequest, WebSocket and
 * sendBeacon are replaced by versions that refuse any other origin, before any MediaPipe code loads.
 * (The vendored bundle's logging upload is also patched out, see assets/models/README.md.)
 */
function blockRemoteOrigins(): void {
  const g = self as unknown as Record<string, any>;
  const sameOrigin = (url: unknown): boolean => new URL(String(url), g.location.href).origin === g.location.origin;
  const refuse = (url: unknown): never => {
    throw new Error(`remote request blocked: ${String(url)}`);
  };
  const realFetch = g.fetch?.bind(g);
  g.fetch = (input: unknown, init?: unknown) => {
    const url = typeof input === "object" && input !== null && "url" in input ? (input as { url: string }).url : input;
    return sameOrigin(url) ? realFetch(input, init) : Promise.reject(new Error(`remote request blocked: ${String(url)}`));
  };
  const RealXhr = g.XMLHttpRequest;
  if (RealXhr) {
    const open = RealXhr.prototype.open;
    RealXhr.prototype.open = function (this: unknown, method: string, url: unknown, ...rest: unknown[]) {
      if (!sameOrigin(url)) refuse(url);
      return open.call(this, method, url, ...rest);
    };
  }
  if (g.WebSocket) g.WebSocket = function (url: unknown) { return refuse(url); };
  if (g.navigator && "sendBeacon" in g.navigator) {
    g.navigator.sendBeacon = (url: unknown) => (sameOrigin(url) ? false : refuse(url));
  }
}
blockRemoteOrigins();

let pose: Awaited<ReturnType<Task<PoseResult>["createFromOptions"]>> | null = null;
let face: Awaited<ReturnType<Task<FaceResult>["createFromOptions"]>> | null = null;
// Loaded the first time a frame is checked for a drink: an app that never looks for drinks never pays for it.
let objects: Promise<Awaited<ReturnType<ObjectTask["createFromOptions"]>>> | null = null;
// The second opinion on a drink: an image classifier that names what the crop around the mouth shows. Loaded with the detector.
let classifier: Promise<Awaited<ReturnType<ClassTask["createFromOptions"]>>> | null = null;
let fileset: { wasmLoaderPath: string; wasmBinaryPath: string } | null = null;
let objectModelUrl = "";
let classifierModelUrl = "";
/** COCO classes that hold something to drink. */
const DRINK_LABELS = ["cup", "wine glass", "bottle"];
/**
 * ImageNet names (or parts of names) of things one drinks from. On the test recording (2026-11-11) the
 * best of these scored 0.24-0.82 in every drinking scene and at most 0.05 everywhere else, including
 * a bottle held at the chest and hands at the face.
 */
const VESSEL_NAMES = ["water bottle", "pop bottle", "beer bottle", "wine bottle", "water jug", "whiskey jug", "coffee mug", "cup", "beer glass", "goblet", "thermos"];

/** Landmark indexes: the pose model's nose, two ears and two shoulders, and the face model's two iris centres. */
const NOSE = 0;
const POSE_EARS = [7, 8];
const LEFT_SHOULDER = 11;
const RIGHT_SHOULDER = 12;
const LEFT_IRIS = 468;
const RIGHT_IRIS = 473;

/** Distance between two normalised points as a fraction of the frame width. */
function widthFraction(a: Point, b: Point, width: number, height: number): number {
  return Math.hypot((a.x - b.x) * width, (a.y - b.y) * height) / width;
}

function derive(width: number, height: number, bodyPoints: Point[] | undefined, facePoints: Point[] | undefined): Metrics {
  const metrics: Metrics = { present: Boolean(bodyPoints || facePoints), eyeDistance: null, headWidth: null, shoulderWidth: null, shoulderTiltDeg: null, neckRatio: null };
  // Ear to ear: the head size the posture and distance checks go by (the pose model keeps the ears when the face model loses the irises).
  const leftEar = bodyPoints?.[POSE_EARS[0]];
  const rightEar = bodyPoints?.[POSE_EARS[1]];
  if (leftEar && rightEar) {
    metrics.headWidth = widthFraction(leftEar, rightEar, width, height);
  }
  const leftEye = facePoints?.[LEFT_IRIS];
  const rightEye = facePoints?.[RIGHT_IRIS];
  if (leftEye && rightEye) {
    metrics.eyeDistance = widthFraction(leftEye, rightEye, width, height);
  }
  const left = bodyPoints?.[LEFT_SHOULDER];
  const right = bodyPoints?.[RIGHT_SHOULDER];
  if (left && right) {
    metrics.shoulderWidth = widthFraction(left, right, width, height);
    metrics.shoulderTiltDeg = (Math.atan2((right.y - left.y) * height, (right.x - left.x) * width) * 180) / Math.PI;
    // Height of the nose above the shoulder line, in shoulder widths: it shrinks when the head sinks towards the shoulders.
    const nose = bodyPoints?.[NOSE];
    if (nose && metrics.shoulderWidth > 0) {
      metrics.neckRatio = (((left.y + right.y) / 2 - nose.y) * height) / (metrics.shoulderWidth * width);
    }
  }
  return metrics;
}

async function init(urls: Record<string, string>): Promise<void> {
  importScripts(urls.bundle);
  fileset = { wasmLoaderPath: urls.wasmLoader, wasmBinaryPath: urls.wasmBinary };
  objectModelUrl = urls.objectModel;
  classifierModelUrl = urls.classifierModel;
  const options = (modelAssetPath: string) => ({ baseOptions: { modelAssetPath, delegate: "CPU" as const }, runningMode: "IMAGE" as const });
  pose = await Vision.PoseLandmarker.createFromOptions(fileset, options(urls.poseModel));
  // Lower than the 0.5 default: on the test webcam (seen from an angle) the face model missed the face in
  // 43% of the frames where the pose model saw the person, and without the face there is no posture or distance.
  face = await Vision.FaceLandmarker.createFromOptions(fileset, { ...options(urls.faceModel), minFaceDetectionConfidence: 0.3, minFacePresenceConfidence: 0.3 });
}

function objectDetector(): NonNullable<typeof objects> {
  if (!fileset) throw new Error("the models are not loaded");
  objects ??= Vision.ObjectDetector.createFromOptions(fileset, {
    baseOptions: { modelAssetPath: objectModelUrl, delegate: "CPU" },
    runningMode: "IMAGE",
    // Low on purpose: the geometry in drink.ts (at the mouth, above the shoulders, held) filters the false alarms.
    scoreThreshold: 0.2,
    maxResults: 5,
    categoryAllowlist: DRINK_LABELS,
  });
  return objects;
}

function vesselClassifier(): NonNullable<typeof classifier> {
  if (!fileset) throw new Error("the models are not loaded");
  classifier ??= Vision.ImageClassifier.createFromOptions(fileset, {
    baseOptions: { modelAssetPath: classifierModelUrl, delegate: "CPU" },
    runningMode: "IMAGE",
    // Everything below this is noise for drink.ts (its lowest threshold is higher).
    scoreThreshold: 0.02,
  });
  return classifier;
}

/** The best score of a thing to drink from among the classifier's answers; 0 when it names none. */
function vesselScore(result: ClassResult): number {
  const found = result.classifications[0]?.categories ?? [];
  return found.reduce((best, c) => (VESSEL_NAMES.some((name) => c.categoryName.includes(name)) ? Math.max(best, c.score) : best), 0);
}

/** Pose landmarks: 9/10 mouth corners, 15/16 wrists. Face landmarks 13/14: the inner lips. */
const POSE_MOUTH = [9, 10];
const POSE_WRISTS = [15, 16];
const FACE_LIPS = [13, 14];

const mid = (a: Point, b: Point): Point => ({ x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 });

/** The drink cues of one frame: mouth, head width, wrists, shoulder line and the drinkable objects. */
/**
 * The square of the frame (in pixels) around the head and the raised hands. The detector shrinks its
 * input to a few hundred pixels: fed the whole frame, a bottle in the hand is too small to be sure of.
 * Null when the head is not found: the whole frame is used then.
 */
function drinkCrop(width: number, height: number, body: Point[] | undefined, facePoints: Point[] | undefined): { x: number; y: number; w: number; h: number } | null {
  const pair = (points: Point[] | undefined, [a, b]: number[]): Point | null => (points?.[a] && points?.[b] ? mid(points[a], points[b]) : null);
  const mouth = pair(facePoints, FACE_LIPS) ?? pair(body, POSE_MOUTH);
  if (!mouth || !body?.[POSE_EARS[0]] || !body[POSE_EARS[1]]) return null;
  const head = widthFraction(body[POSE_EARS[0]], body[POSE_EARS[1]], width, height) * width;
  if (!(head > 0)) return null;
  // 3 head widths on every side of the mouth: room for a tall bottle tilted any way.
  const side = Math.round(Math.min(height, width, Math.max(head * 6, 256)));
  const x = Math.round(Math.min(Math.max(mouth.x * width - side / 2, 0), width - side));
  const y = Math.round(Math.min(Math.max(mouth.y * height - side / 2, 0), height - side));
  return { x, y, w: side, h: side };
}

function drinkCues(width: number, height: number, body: (Point & { visibility?: number })[] | undefined, facePoints: Point[] | undefined, found: ObjectResult, vessel: number, origin = { x: 0, y: 0 }): NonNullable<Metrics["drink"]> {
  const at = (points: Point[] | undefined, [a, b]: number[]): Point | null => (points?.[a] && points?.[b] ? mid(points[a], points[b]) : null);
  // The face model finds the lips best, but a cup in front of the mouth can hide the face: the pose model is the fallback.
  const mouth = at(facePoints, FACE_LIPS) ?? at(body, POSE_MOUTH);
  const ears = body && body[POSE_EARS[0]] && body[POSE_EARS[1]] ? widthFraction(body[POSE_EARS[0]], body[POSE_EARS[1]], width, height) : null;
  const wrists = POSE_WRISTS.map((i) => body?.[i]).filter((p): p is Point & { visibility?: number } => p !== undefined && (p.visibility ?? 1) > 0.5);
  const left = body?.[LEFT_SHOULDER];
  const right = body?.[RIGHT_SHOULDER];
  const objectsFound = found.detections.flatMap((d) => {
    const best = d.categories[0];
    const box = d.boundingBox;
    return best && box ? [{ label: best.categoryName, score: best.score, x: (box.originX + origin.x) / width, y: (box.originY + origin.y) / height, w: box.width / width, h: box.height / height }] : [];
  });
  return {
    aspect: width / height,
    mouth,
    headWidth: ears && ears > 0 ? ears : null,
    wrists: wrists.map((p) => ({ x: p.x, y: p.y })),
    shoulderY: left && right ? (left.y + right.y) / 2 : null,
    // Any wrist above the shoulder line, sure or not: a hand that tips a cup is half hidden by it.
    handUp: Boolean(left && right && POSE_WRISTS.some((i) => body?.[i] !== undefined && body[i].y < (left.y + right.y) / 2)),
    vessel,
    objects: objectsFound,
  };
}

/**
 * True when a wrist is up at chest height or higher, as it is while drinking. Chest height, not the
 * shoulder line: the hand that holds a big bottle by its body stays below the shoulders (seen in a real test).
 */
function handRaised(body: Point[] | undefined): boolean {
  const left = body?.[LEFT_SHOULDER];
  const right = body?.[RIGHT_SHOULDER];
  if (!body || !left || !right) return false;
  const shoulderY = (left.y + right.y) / 2;
  // As far below the shoulders as the nose is above them.
  const chestY = shoulderY + Math.max(body[NOSE] ? shoulderY - body[NOSE].y : 0, 0);
  // A wrist out of the frame is placed by the model below the picture, so it never passes this test.
  return POSE_WRISTS.some((i) => body[i] !== undefined && body[i].y < chestY);
}

/**
 * `withPoints` (dev-only debug window): also send the landmark coordinates, to draw them over the
 * live picture. `withDrink`: also run the object detector and send the drink cues, on every frame
 * ("always") or only on frames with a hand up at the head ("raised": the detector is the costly
 * part, and without a raised hand nobody is drinking).
 */
async function analyse(bitmap: ImageBitmap, withPoints: boolean, withDrink: "always" | "raised" | undefined): Promise<Metrics> {
  if (!pose || !face) throw new Error("the models are not loaded");
  const body = pose.detect(bitmap).landmarks[0];
  const faceLandmarks = face.detect(bitmap).faceLandmarks[0];
  const metrics = derive(bitmap.width, bitmap.height, body, faceLandmarks);
  metrics.handRaised = handRaised(body);
  if (withDrink === "always" || (withDrink === "raised" && metrics.handRaised)) {
    // Awaited only here: the detector and the classifier load the first time they are needed.
    const [detector, namer] = await Promise.all([objectDetector(), vesselClassifier()]);
    const crop = drinkCrop(bitmap.width, bitmap.height, body, faceLandmarks);
    if (crop) {
      // A copy of part of the frame, in memory only, dropped as soon as the two models have seen it.
      const part = await createImageBitmap(bitmap, crop.x, crop.y, crop.w, crop.h);
      try {
        metrics.drink = drinkCues(bitmap.width, bitmap.height, body, faceLandmarks, detector.detect(part), vesselScore(namer.classify(part)), crop);
      } finally {
        part.close();
      }
    } else {
      metrics.drink = drinkCues(bitmap.width, bitmap.height, body, faceLandmarks, detector.detect(bitmap), vesselScore(namer.classify(bitmap)));
    }
  }
  if (withPoints) {
    const xy = (points: Point[] | undefined) => points?.map((p) => ({ x: p.x, y: p.y })) ?? null;
    metrics.points = { pose: xy(body), face: xy(faceLandmarks) };
  }
  return metrics;
}

scope.onmessage = (event) => {
  const message = event.data as { type: string; id?: number; urls?: Record<string, string>; bitmap?: ImageBitmap; withPoints?: boolean; withDrink?: "always" | "raised" };
  if (message.type === "init" && message.urls) {
    init(message.urls).then(
      () => scope.postMessage({ type: "ready" }),
      (e: unknown) => scope.postMessage({ type: "error", id: null, message: String(e) }),
    );
  } else if (message.type === "frame" && message.bitmap) {
    const bitmap = message.bitmap;
    // Async only because the object detector loads on the first drink watch; the page sends one frame at a time.
    analyse(bitmap, message.withPoints === true, message.withDrink)
      .then(
        (metrics) => scope.postMessage({ type: "metrics", id: message.id, metrics }),
        (e: unknown) => scope.postMessage({ type: "error", id: message.id, message: String(e) }),
      )
      .finally(() => {
        // The pixels are dropped the moment inference is done, whatever happened.
        bitmap.close();
      });
  }
};
