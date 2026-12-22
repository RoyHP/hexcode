// The app's dictation, as a program of its own beside the app:
// `hexcode-dictate`. It listens to the Mac's microphone (or reads a sound
// file, which is how it is tested), has the speech framework that came
// with macOS 26 turn what it hears into text on this Mac, and says what
// it heard on its standard output, a line at a time. The app starts one
// for each dictation and reads those lines (`src/dictation/engine.rs`).
// Nothing here opens a network connection or writes a file, and the
// audio goes no further than the framework.
//
//   hexcode-dictate listen [--locale ID] [--readings] [--trace]
//                          [--file PATH [--realtime] [--changes SECONDS[:COUNT]] [--lost]]
//   hexcode-dictate check  [--locale ID]
//   hexcode-dictate locales
//
// What `listen` prints, fields parted by tabs, one line each:
//
//   state <TAB> asking              the Mac is asking leave to use the microphone
//   state <TAB> model               the language's model is being looked for
//   state <TAB> downloading <TAB> F the model is being downloaded, F of it (0 to 1) here
//   state <TAB> listening <TAB> LOCALE
//   level <TAB> F                   how loud, 0 to 1 (at most twenty a second)
//   interim <TAB> TEXT              words that may still change (replaces the last such line)
//   final <TAB> TEXT                words that will not change (added to what came before)
//                                   (with `--readings`, in English, the other readings of
//                                   the same sound come after the first, likeliest first)
//   done                            all that was heard has been said
//   error <TAB> KIND <TAB> TEXT     it cannot go on; KIND is one of
//                                   old, unsupported, locale, model, permission,
//                                   device, file, failed
//
// What it reads on its standard input: `stop` (finish what was heard and
// say it), and anything else or the end of input (leave at once, saying
// nothing more). It leaves too when the program that started it goes,
// whoever holds that input. So it never outlives the app.
//
// The microphone may change while it listens (headphones put on or
// taken off; some change how they work the moment they are listened
// to). It is then listened to afresh, in the same transcription. With a
// sound file that is tried out without one: `--changes 1.5:2` has the
// file's sound break off and change its form after each second and a
// half, twice in all (without a count, each time), as a microphone's
// does, and `--lost` has it not come back.
//
// It is built for the oldest macOS the app runs on, and everything of the
// new framework is behind a check for macOS 26: on an older Mac it says
// `error old` and leaves.

import AVFoundation
import Foundation
import Speech

// MARK: - What is said

/// Lines go out whole and in order, whichever thread says them.
enum Out {
    private static let lock = NSLock()
    private static let began = DispatchTime.now()
    nonisolated(unsafe) static var trace = false

    static func say(_ fields: String...) { say(fields) }

    static func say(_ fields: [String]) {
        let line = fields.map(clean).joined(separator: "\t")
        lock.lock()
        fputs(line, stdout)
        fputs("\n", stdout)
        fflush(stdout)
        lock.unlock()
    }

    /// For measuring only (`--trace`), on standard error: how long the
    /// program has run, in milliseconds, and a note.
    static func note(_ text: @autoclosure () -> String) {
        guard trace else { return }
        // (`began` is made the first time it is read: read first, or the
        // first note would count from a moment after its own.)
        let from = began.uptimeNanoseconds
        let ms = (DispatchTime.now().uptimeNanoseconds - from) / 1_000_000
        lock.lock()
        fputs("[\(ms) ms] \(text())\n", stderr)
        lock.unlock()
    }

    /// Everything said has gone out; nothing more is said. (The lock is
    /// kept: whoever asked is leaving.)
    static func finish() {
        lock.lock()
        fflush(stdout)
    }

    /// A field holds no tab and no line break, so a line is always one
    /// message.
    private static func clean(_ field: String) -> String {
        String(field.map { $0 == "\t" || $0.isNewline ? " " : $0 })
    }
}

/// Leave, from whichever thread: what was said has gone out, and
/// nothing else is run on the way (other threads are still at work).
func leave(_ code: Int32) -> Never {
    Out.finish()
    _exit(code)
}

func fail(_ kind: String, _ text: String) -> Never {
    Out.say("error", kind, text)
    leave(1)
}

// MARK: - What is asked

struct Asked {
    var command = "listen"
    var locale: String?
    var file: String?
    var realtime = false
    /// Whether the framework's other readings of what it hears are said
    /// too: the app picks among them by the names it knows
    /// (`src/dictation/words.rs`).
    var readings = false
    /// The stand-in for a microphone that changes: how much sound comes
    /// before each change, how many there are, and whether there is no
    /// going on after one.
    var changes: (every: Double, count: Int)?
    var lost = false

    init(_ arguments: [String]) {
        var rest = arguments.dropFirst()
        if let first = rest.first, !first.hasPrefix("-") {
            command = first
            rest = rest.dropFirst()
        }
        while let flag = rest.popFirst() {
            switch flag {
            case "--locale": locale = rest.popFirst()
            case "--file": file = rest.popFirst()
            case "--realtime": realtime = true
            case "--readings": readings = true
            case "--changes":
                let parts = (rest.popFirst() ?? "").split(separator: ":")
                guard let every = parts.first.flatMap({ Double($0) }), every > 0 else {
                    fail("failed", "--changes takes SECONDS[:COUNT]")
                }
                changes = (every, parts.count > 1 ? Int(parts[1]) ?? 0 : Int.max)
            case "--lost": lost = true
            case "--trace": Out.trace = true
            default: fail("failed", "unknown option \(flag)")
            }
        }
    }

    /// The language asked for, or nil for the one the Mac is set to.
    var wanted: Locale? {
        guard let locale, !locale.isEmpty, locale != "system" else { return nil }
        return Locale(identifier: locale)
    }

    /// The same, as it is said to the user.
    var wantedName: String {
        wanted?.identifier(.bcp47) ?? "the Mac is set to"
    }
}

/// Told once, from the thread that reads standard input, that the app
/// asked for what was heard.
final class Stop: @unchecked Sendable {
    private let lock = NSLock()
    private var asked = false
    private var waiting: [CheckedContinuation<Void, Never>] = []

    func ask() {
        lock.lock()
        asked = true
        let all = waiting
        waiting = []
        lock.unlock()
        for one in all { one.resume() }
    }

    var isAsked: Bool {
        lock.lock()
        defer { lock.unlock() }
        return asked
    }

    func wait() async {
        await withCheckedContinuation { (one: CheckedContinuation<Void, Never>) in
            lock.lock()
            if asked {
                lock.unlock()
                one.resume()
            } else {
                waiting.append(one)
                lock.unlock()
            }
        }
    }
}

// MARK: - Sound

/// How loud a buffer is, from 0 (nothing) to 1 (as loud as speech close
/// to the microphone gets): its mean power between -50 dB and -10 dB.
func loudness(of buffer: AVAudioPCMBuffer) -> Float {
    guard let channels = buffer.floatChannelData, buffer.frameLength > 0 else { return 0 }
    let samples = UnsafeBufferPointer(start: channels[0], count: Int(buffer.frameLength))
    var sum: Float = 0
    for sample in samples { sum += sample * sample }
    let mean = sum / Float(samples.count)
    guard mean > 0 else { return 0 }
    let decibels = 10 * log10(mean)
    return min(1, max(0, (decibels + 50) / 40))
}

/// Says how loud it is, twenty times a second at the most.
final class Meter: @unchecked Sendable {
    private var last = DispatchTime(uptimeNanoseconds: 0)
    private var loudest: Float = 0

    func heard(_ buffer: AVAudioPCMBuffer) {
        loudest = max(loudest, loudness(of: buffer))
        let now = DispatchTime.now()
        guard now.uptimeNanoseconds - last.uptimeNanoseconds >= 50_000_000 else { return }
        last = now
        Out.say("level", String(format: "%.2f", loudest))
        loudest = 0
    }
}

/// One voice out of a sound with several channels: the loudest of them,
/// as it is. (An audio interface gives a channel for each of its inputs,
/// and the microphone may be in any of them. Mixed together it would be
/// the quieter for every input with nothing in it, and could come to
/// nothing where two carry the same voice the other way up.) It stays
/// with a channel until another is clearly louder.
final class Loudest {
    /// How loud each channel has been lately: up at once, down slowly, so
    /// that a pause between words does not lose the one spoken into.
    private var lately: [Float] = []
    private var chosen = 0

    func voice(of sound: AVAudioPCMBuffer) -> AVAudioPCMBuffer {
        let format = sound.format
        let count = Int(format.channelCount)
        let frames = Int(sound.frameLength)
        guard count > 1, frames > 0, let channels = sound.floatChannelData,
            let mono = AVAudioFormat(
                commonFormat: .pcmFormatFloat32, sampleRate: format.sampleRate, channels: 1,
                interleaved: false),
            let out = AVAudioPCMBuffer(pcmFormat: mono, frameCapacity: sound.frameLength),
            let to = out.floatChannelData
        else { return sound }
        // (Where a channel's samples begin, and how far apart they are.)
        let step = format.isInterleaved ? count : 1
        func samples(_ channel: Int) -> UnsafeMutablePointer<Float> {
            format.isInterleaved ? channels[0] + channel : channels[channel]
        }
        let first = lately.count != count
        if first { lately = Array(repeating: 0, count: count) }
        for channel in 0..<count {
            let from = samples(channel)
            var sum: Float = 0
            for frame in 0..<frames { sum += from[frame * step] * from[frame * step] }
            let now = sum.isFinite ? sum / Float(frames) : 0
            let share: Float = first ? 1 : (now > lately[channel] ? 0.5 : 0.05)
            lately[channel] += (now - lately[channel]) * share
        }
        let loudest = lately.indices.max { lately[$0] < lately[$1] } ?? 0
        let before = first ? loudest : chosen
        // (Four times the power: six decibels.)
        if first || lately[loudest] > 4 * lately[chosen] { chosen = loudest }
        let (old, new) = (samples(before), samples(chosen))
        // From one to another over a moment, or it would click.
        let turn = before == chosen ? 0 : min(frames, 256)
        for frame in 0..<turn {
            let part = Float(frame) / Float(turn)
            to[0][frame] = old[frame * step] * (1 - part) + new[frame * step] * part
        }
        for frame in turn..<frames { to[0][frame] = new[frame * step] }
        out.frameLength = sound.frameLength
        return out
    }
}

/// Sound as it comes, made into the form the framework asked for: at the
/// rate and in the samples wanted. What does the fitting is made when
/// the first sound comes, from the form that sound is really in.
final class Fitted: @unchecked Sendable {
    private let wanted: AVAudioFormat
    private var converter: AVAudioConverter?
    private var from: AVAudioFormat?
    /// Sound came in a form nothing can be made of.
    private(set) var unfit = false

    init(to wanted: AVAudioFormat) {
        self.wanted = wanted
    }

    func fit(_ buffer: AVAudioPCMBuffer) -> AVAudioPCMBuffer? {
        if from != buffer.format {
            from = buffer.format
            converter = nil
            if buffer.format != wanted {
                guard let made = AVAudioConverter(from: buffer.format, to: wanted) else {
                    unfit = true
                    return nil
                }
                // Nothing held back at the start: the words are wanted as
                // they come.
                made.primeMethod = .none
                converter = made
            }
        }
        guard let converter else { return buffer.format == wanted ? buffer : nil }
        let ratio = wanted.sampleRate / buffer.format.sampleRate
        let room = AVAudioFrameCount((Double(buffer.frameLength) * ratio).rounded(.up)) + 32
        guard let out = AVAudioPCMBuffer(pcmFormat: wanted, frameCapacity: room) else { return nil }
        var given = false
        var problem: NSError?
        let status = converter.convert(to: out, error: &problem) { _, state in
            if given {
                state.pointee = .noDataNow
                return nil
            }
            given = true
            state.pointee = .haveData
            return buffer
        }
        guard status != .error, problem == nil, out.frameLength > 0 else { return nil }
        return out
    }
}

/// Where sound comes from, a buffer at a time: a microphone, or a file.
protocol Sound: AnyObject {
    /// Told, from any thread, that the sound has broken off and has to be
    /// begun again.
    var changed: () -> Void { get set }
    /// Begin, or begin again after `stop`.
    func start(_ heard: @escaping (AVAudioPCMBuffer) -> Void) throws
    /// No more is heard once this returns.
    func stop()
}

struct Trouble: LocalizedError {
    let errorDescription: String?
    init(_ text: String) { errorDescription = text }
}

/// The Mac's microphone: whichever the system is set to when it is
/// started.
final class Microphone: Sound {
    var changed: () -> Void = {}
    private var engine: AVAudioEngine?
    private var watching: NSObjectProtocol?

    func start(_ heard: @escaping (AVAudioPCMBuffer) -> Void) throws {
        // (A new engine each time. One that has seen the microphone
        // change may still give out the form the old one had, and a tap
        // put in for that ends the program.)
        let engine = AVAudioEngine()
        let input = engine.inputNode
        let natural = input.outputFormat(forBus: 0)
        guard natural.sampleRate > 0, natural.channelCount > 0 else {
            throw Trouble("This Mac has no microphone to listen with.")
        }
        Out.note("microphone: \(natural)")
        self.engine = engine
        // (In whatever form the microphone gives it when it comes: the
        // form asked of it now may not be its form by then.)
        input.installTap(onBus: 0, bufferSize: 2048, format: nil) { buffer, _ in heard(buffer) }
        // The microphone taken away or changed stops the engine, which
        // says so with this. (It is watched from before it starts: with
        // some headphones the change comes of starting it.)
        watching = NotificationCenter.default.addObserver(
            forName: .AVAudioEngineConfigurationChange, object: engine, queue: nil
        ) { [weak self] _ in self?.changed() }
        do {
            engine.prepare()
            try engine.start()
        } catch {
            stop()
            throw Trouble("The microphone could not be started: \(error.localizedDescription)")
        }
    }

    func stop() {
        if let watching { NotificationCenter.default.removeObserver(watching) }
        watching = nil
        engine?.inputNode.removeTap(onBus: 0)
        engine?.stop()
        engine = nil
    }
}

/// A sound file in a microphone's place, a tenth of a second at a time;
/// in real time, no faster than it was spoken. It can be told to change
/// as a microphone does (see the top of this file): it breaks off, says
/// so, and goes on where it was, in another form, when begun again.
final class Played: Sound, @unchecked Sendable {
    var changed: () -> Void = {}
    /// Told when the file is at its end.
    var ended: () -> Void = {}
    private let file: AVAudioFile
    private let realtime: Bool
    private let every: Double
    private var changes: Int
    private let lost: Bool
    private var starts = 0
    private var fed: Double = 0
    private let lock = NSLock()
    private var stopping = false
    private var over: DispatchSemaphore?

    init(_ file: AVAudioFile, _ asked: Asked) {
        self.file = file
        realtime = asked.realtime
        every = asked.changes?.every ?? .infinity
        changes = asked.changes?.count ?? 0
        lost = asked.lost
    }

    private var isStopping: Bool {
        lock.lock()
        defer { lock.unlock() }
        return stopping
    }

    func start(_ heard: @escaping (AVAudioPCMBuffer) -> Void) throws {
        if lost && starts > 0 { throw Trouble("The microphone is gone.") }
        starts += 1
        // Every second time in another form: at another rate.
        let other = starts % 2 == 0
            ? AVAudioFormat(standardFormatWithSampleRate: 48_000, channels: 1).map(Fitted.init) : nil
        stopping = false
        let over = DispatchSemaphore(value: 0)
        self.over = over
        let thread = Thread { [self] in
            play(heard, as: other)
            over.signal()
        }
        thread.start()
    }

    private func play(_ heard: (AVAudioPCMBuffer) -> Void, as other: Fitted?) {
        let natural = file.processingFormat
        let step = AVAudioFrameCount(natural.sampleRate / 10)
        let began = DispatchTime.now().uptimeNanoseconds
        var now: Double = 0
        while !isStopping {
            if now >= every && changes > 0 {
                changes -= 1
                changed()
                return
            }
            guard let buffer = AVAudioPCMBuffer(pcmFormat: natural, frameCapacity: step),
                (try? file.read(into: buffer, frameCount: step)) != nil,
                buffer.frameLength > 0
            else {
                Out.note("fed \(String(format: "%.2f", fed)) s of sound")
                ended()
                return
            }
            if let form = other {
                if let fit = form.fit(buffer) { heard(fit) }
            } else {
                heard(buffer)
            }
            now += Double(buffer.frameLength) / natural.sampleRate
            fed += Double(buffer.frameLength) / natural.sampleRate
            if realtime {
                let due = began + UInt64(now * 1_000_000_000)
                let at = DispatchTime.now().uptimeNanoseconds
                if due > at { Thread.sleep(forTimeInterval: Double(due - at) / 1_000_000_000) }
            }
        }
    }

    func stop() {
        lock.lock()
        stopping = true
        lock.unlock()
        over?.wait()
        over = nil
    }
}

/// Keeps a sound heard while it changes: when it breaks off it is begun
/// again, what is heard going on into the same transcription. So many
/// times and no more in so long: one that will not start again, or that
/// changes every time it does, is given up.
final class Ear: @unchecked Sendable {
    /// How long a change is given to be over before the sound is begun
    /// again (one change is often said several times), and how long one
    /// that would not start is left.
    private static let settle = 0.15
    private static let retry = 0.4
    /// How often it is begun again within how many seconds at the most.
    private static let most = 5
    private static let within: UInt64 = 10_000_000_000

    private let sound: Sound
    private let heard: (AVAudioPCMBuffer) -> Void
    private let given: () -> Void
    /// Everything below is only touched here.
    private let queue = DispatchQueue(label: "ear")
    private var again: [UInt64] = []
    private var waiting = false
    private var over = false
    private var trouble: String?

    /// `given` is told if the sound is given up.
    init(
        _ sound: Sound, heard: @escaping (AVAudioPCMBuffer) -> Void, given: @escaping () -> Void
    ) {
        self.sound = sound
        // (One buffer at a time, whatever threads they come on: the last
        // of one microphone may still be on its way as the next begins.)
        let one = NSLock()
        self.heard = { buffer in
            one.lock()
            heard(buffer)
            one.unlock()
        }
        self.given = given
    }

    /// Begin. A sound that cannot be begun at all is trouble at once.
    func start() throws {
        sound.changed = { [weak self] in self?.changed() }
        try queue.sync { try sound.start(heard) }
    }

    /// Stop hearing. Returns why, if it was given up before.
    func stop() -> String? {
        queue.sync {
            if !over { sound.stop() }
            over = true
            return trouble
        }
    }

    /// Nothing more can be made of the sound.
    func giveUp(_ why: String) {
        queue.async { self.end(why) }
    }

    private func end(_ why: String) {
        guard !over else { return }
        over = true
        trouble = why
        sound.stop()
        given()
    }

    private func changed() {
        queue.async {
            Out.note("the microphone changed")
            self.wait(Self.settle, "The microphone keeps changing.")
        }
    }

    /// Begin again in a moment, unless that is on its way already. `why`
    /// is what is said if it has been done too often.
    private func wait(_ seconds: Double, _ why: String) {
        guard !over, !waiting else { return }
        waiting = true
        queue.asyncAfter(deadline: .now() + seconds) {
            self.waiting = false
            guard !self.over else { return }
            let now = DispatchTime.now().uptimeNanoseconds
            self.again.removeAll { now - $0 > Self.within }
            guard self.again.count < Self.most else { return self.end(why) }
            self.again.append(now)
            self.sound.stop()
            // (Nothing is heard meanwhile, and the meter says so.)
            Out.say("level", "0.00")
            do {
                try self.sound.start(self.heard)
                Out.note("listening again")
            } catch {
                Out.note("not started: \(error.localizedDescription)")
                self.wait(
                    Self.retry, "The microphone changed, and dictation could not go on with it.")
            }
        }
    }
}

/// How far a download has got, said once for each hundredth of it.
final class Said: @unchecked Sendable {
    private let lock = NSLock()
    private var last = -1

    func say(_ fraction: Double) {
        let hundredths = Int((min(1, max(0, fraction)) * 100).rounded(.down))
        lock.lock()
        let new = hundredths > last
        if new { last = hundredths }
        lock.unlock()
        if new { Out.say("state", "downloading", String(format: "%.2f", Double(hundredths) / 100)) }
    }
}

// MARK: - Listening

@available(macOS 26.0, *)
enum Listening {
    /// The language to listen for: the one asked for, or the first of
    /// the languages the Mac is set to that dictation knows. Nil where it
    /// knows none of them.
    static func locale(for asked: Asked) async -> Locale? {
        if let wanted = asked.wanted { return await known(wanted) }
        for language in Locale.preferredLanguages {
            if let found = await known(Locale(identifier: language)) { return found }
        }
        return await known(Locale.current)
    }

    /// The framework's own name for a language, or nil where it has none.
    static func known(_ wanted: Locale) async -> Locale? {
        // (A language named without a region is left to the rules below:
        // the framework would answer with any region of it.)
        if wanted.region != nil,
            let exact = await SpeechTranscriber.supportedLocale(equivalentTo: wanted)
        {
            return exact
        }
        // "en-NL" and the like: a language the framework knows, in a
        // region it has no model for. One of the language's models does:
        // one that is on the Mac already, or the one for the region the
        // language is most at home in, or the first by name.
        guard let language = wanted.language.languageCode?.identifier else { return nil }
        let all = await SpeechTranscriber.supportedLocales
            .filter { $0.language.languageCode?.identifier == language }
            .sorted { $0.identifier < $1.identifier }
        let installed = Set(await SpeechTranscriber.installedLocales.map(\.identifier))
        let home = Locale.Language(identifier: language).maximalIdentifier
        return all.first { installed.contains($0.identifier) && $0.language.maximalIdentifier == home }
            ?? all.first { installed.contains($0.identifier) }
            ?? all.first { $0.language.maximalIdentifier == home }
            ?? all.first
    }

    static func transcriber(_ locale: Locale, readings: Bool = false) -> SpeechTranscriber {
        SpeechTranscriber(
            locale: locale,
            transcriptionOptions: [],
            reportingOptions: readings
                ? [.volatileResults, .fastResults, .alternativeTranscriptions]
                : [.volatileResults, .fastResults],
            attributeOptions: [])
    }

    /// The model for the language, downloaded first if it is not on the
    /// Mac yet, saying how far the download has got.
    static func model(for transcriber: SpeechTranscriber) async {
        Out.say("state", "model")
        let status = await AssetInventory.status(forModules: [transcriber])
        Out.note("model status: \(status)")
        if status == .installed { return }
        if status == .unsupported {
            fail("model", "This Mac has no dictation model for that language.")
        }
        do {
            // macOS keeps only so many languages' models for one app. The
            // one wanted now matters more than one wanted before.
            let wanted = Set(transcriber.selectedLocales.map(\.identifier))
            let kept = await AssetInventory.reservedLocales
            if kept.count >= AssetInventory.maximumReservedLocales,
                let other = kept.first(where: { !wanted.contains($0.identifier) })
            {
                await AssetInventory.release(reservedLocale: other)
            }
            guard
                let request = try await AssetInventory.assetInstallationRequest(
                    supporting: [transcriber])
            else { return }
            let progress = request.progress
            let said = Said()
            said.say(0)
            let watching = progress.observe(\.fractionCompleted) { progress, _ in
                said.say(progress.fractionCompleted)
                Out.note(
                    "download: \(progress.completedUnitCount) of \(progress.totalUnitCount)")
            }
            defer { watching.invalidate() }
            try await request.downloadAndInstall()
            Out.note("model downloaded")
        } catch {
            fail("model", "The dictation model could not be downloaded: \(error.localizedDescription)")
        }
    }

    /// Leave to use the microphone: asked for the first time it is
    /// needed, which is the one time macOS shows its question.
    static func leave() async {
        switch AVCaptureDevice.authorizationStatus(for: .audio) {
        case .authorized:
            return
        case .notDetermined:
            Out.say("state", "asking")
            if await AVCaptureDevice.requestAccess(for: .audio) { return }
            fail("permission", "The microphone was not allowed.")
        default:
            fail("permission", "The microphone is not allowed.")
        }
    }

    static func run(_ asked: Asked, stop: Stop) async {
        guard SpeechTranscriber.isAvailable else {
            fail("unsupported", "This Mac cannot run on-device dictation.")
        }
        guard let locale = await locale(for: asked) else {
            fail("locale", "Dictation does not know the language \(asked.wantedName).")
        }
        Out.note("locale: \(locale.identifier(.bcp47))")
        // (Only for English is anything made of them; other languages are
        // heard as they are without.)
        let english = locale.language.languageCode?.identifier == "en"
        let transcriber = transcriber(locale, readings: asked.readings && english)

        // The source before the model, so that what cannot work is said
        // at once, and no model is fetched for a dictation there cannot
        // be: no file, no microphone, or no leave to use it.
        let source: Source
        if let path = asked.file {
            do {
                source = .file(try AVAudioFile(forReading: URL(fileURLWithPath: path)))
            } catch {
                fail("file", "The sound file cannot be read: \(error.localizedDescription)")
            }
        } else {
            guard AVCaptureDevice.default(for: .audio) != nil else {
                fail("device", "This Mac has no microphone to listen with.")
            }
            await leave()
            source = .microphone
        }
        await model(for: transcriber)

        let analyzer = SpeechAnalyzer(
            modules: [transcriber],
            options: .init(priority: .userInitiated, modelRetention: .lingering))
        guard
            let format = await SpeechAnalyzer.bestAvailableAudioFormat(
                compatibleWith: [transcriber])
        else {
            fail("failed", "Dictation gave no sound format to listen in.")
        }
        Out.note("format: \(format)")
        let (inputs, feed) = AsyncStream<AnalyzerInput>.makeStream()
        do {
            try await analyzer.prepareToAnalyze(in: format)
            try await analyzer.start(inputSequence: inputs)
        } catch {
            fail("failed", "Dictation could not start: \(error.localizedDescription)")
        }

        // What is heard, said as it comes.
        let hearing = Task {
            do {
                for try await result in transcriber.results {
                    let text = String(result.text.characters)
                    Out.note(
                        "\(result.isFinal ? "final" : "interim") "
                            + "through \(String(format: "%.2f", result.range.end.seconds)) s: \(text)")
                    // (The first of them is the text itself, as a rule.)
                    let others = result.alternatives.map { String($0.characters) }
                        .filter { $0 != text }
                    Out.say([result.isFinal ? "final" : "interim", text] + others)
                }
            } catch {
                fail("failed", "Dictation stopped: \(error.localizedDescription)")
            }
        }

        let meter = Meter()
        let fitted = Fitted(to: format)
        let sound: Sound
        let kind: String
        switch source {
        case .microphone:
            sound = Microphone()
            kind = "device"
        case .file(let file):
            let played = Played(file, asked)
            played.ended = { stop.ask() }
            sound = played
            kind = asked.changes == nil ? "file" : "device"
        }
        // (Weak, or the two would hold each other: what is heard is the
        // ear's, and may have the ear give up.)
        weak var hearer: Ear?
        let loudest = Loudest()
        let ear = Ear(sound) { heard in
            let buffer = loudest.voice(of: heard)
            meter.heard(buffer)
            if let fit = fitted.fit(buffer) {
                feed.yield(AnalyzerInput(buffer: fit))
            } else if fitted.unfit {
                hearer?.giveUp("The sound is in a form dictation cannot take.")
            }
        } given: {
            stop.ask()
        }
        hearer = ear
        do {
            try ear.start()
        } catch {
            fail(kind, error.localizedDescription)
        }
        Out.say("state", "listening", locale.identifier(.bcp47))
        await stop.wait()
        let trouble = ear.stop()

        // No more sound: what is still held back is settled and said.
        feed.finish()
        do {
            try await analyzer.finalizeAndFinishThroughEndOfInput()
        } catch {
            fail("failed", "Dictation could not finish: \(error.localizedDescription)")
        }
        await hearing.value
        // (What was heard before the microphone went is said first.)
        if let trouble { fail(kind, trouble) }
        Out.say("done")
    }

    enum Source {
        case microphone
        case file(AVAudioFile)
    }

    /// What `check` says: everything that can be known without asking
    /// the user anything.
    static func check(_ asked: Asked) async {
        Out.say("available", SpeechTranscriber.isAvailable ? "yes" : "no")
        let microphone: String
        switch AVCaptureDevice.authorizationStatus(for: .audio) {
        case .authorized: microphone = "allowed"
        case .notDetermined: microphone = "not asked"
        case .denied: microphone = "denied"
        case .restricted: microphone = "restricted"
        @unknown default: microphone = "unknown"
        }
        Out.say("microphone", microphone)
        let speech: String
        switch SFSpeechRecognizer.authorizationStatus() {
        case .authorized: speech = "allowed"
        case .notDetermined: speech = "not asked"
        case .denied: speech = "denied"
        case .restricted: speech = "restricted"
        @unknown default: speech = "unknown"
        }
        Out.say("speech recognition", speech)
        Out.say("wanted", asked.wanted?.identifier(.bcp47) ?? "system")
        Out.say("set to", Locale.preferredLanguages.joined(separator: " "))
        guard SpeechTranscriber.isAvailable, let locale = await locale(for: asked) else {
            Out.say("locale", "none")
            return
        }
        Out.say("locale", locale.identifier(.bcp47))
        let status = await AssetInventory.status(forModules: [transcriber(locale)])
        Out.say("model", "\(status)")
        let kept = await AssetInventory.reservedLocales.map { $0.identifier(.bcp47) }
        Out.say("kept for this program", kept.joined(separator: " "))
        Out.say("most it may keep", "\(AssetInventory.maximumReservedLocales)")
    }

    static func locales() async {
        let installed = Set(await SpeechTranscriber.installedLocales.map { $0.identifier(.bcp47) })
        for locale in await SpeechTranscriber.supportedLocales.map({ $0.identifier(.bcp47) }).sorted() {
            Out.say(locale, installed.contains(locale) ? "installed" : "to download")
        }
    }
}

// MARK: - The program

/// Leaves when the program that started this one goes, however it goes.
/// Standard input ends then too, as a rule; but another program the app
/// started at the same moment may have been given the other end of it by
/// mistake, and would keep it, and this one with the microphone open.
enum Parent {
    nonisolated(unsafe) private static var watching: DispatchSourceProcess?

    static func watch() {
        let parent = getppid()
        // (1 is what a program has once its own has gone.)
        guard parent > 1 else { leave(0) }
        let source = DispatchSource.makeProcessSource(
            identifier: parent, eventMask: .exit, queue: .global(qos: .userInitiated))
        source.setEventHandler { leave(0) }
        source.resume()
        watching = source
        // Gone while that was being set up: nothing would come of it.
        if getppid() != parent { leave(0) }
    }
}

@main
enum Program {
    static func main() async {
        let asked = Asked(CommandLine.arguments)
        guard #available(macOS 26.0, *) else {
            fail("old", "Dictation needs macOS 26 or later.")
        }
        switch asked.command {
        case "check":
            await Listening.check(asked)
        case "locales":
            await Listening.locales()
        case "listen":
            Parent.watch()
            let stop = Stop()
            // Standard input is the app's hold on this program: `stop`
            // asks for what was heard, and anything else, or its end (the
            // app gone), ends the program there.
            let reader = Thread {
                while let line = readLine() {
                    if line == "stop" {
                        stop.ask()
                    } else {
                        leave(0)
                    }
                }
                leave(0)
            }
            reader.start()
            await Listening.run(asked, stop: stop)
        default:
            fail("failed", "unknown command \(asked.command)")
        }
        leave(0)
    }
}
