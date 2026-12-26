// swiftc -O -o read read.swift
// Reads JSON lines {id, text}. For each: its sentences, their Ukrainian from Apple's
// on-device translator, and what each English word is.
import Foundation
import NaturalLanguage
import Translation

struct Text: Codable { var id: Int; var text: String }
struct Word: Codable { var at: Int; var end: Int; var text: String; var tag: String; var lemma: String }
struct Sentence: Codable { var id: Int; var text: String; var uk: String; var ms: Int; var words: [Word] }
let session = TranslationSession(installedSource: .init(identifier: "en"), target: .init(identifier: "uk"))
// "phrases": only translate each {id, text}, no words.
let phrases = CommandLine.arguments.contains("phrases")
// "tags": only what each English word is, no Ukrainian.
let tagsOnly = CommandLine.arguments.contains("tags")
while let line = readLine() {
    if phrases, let t = try? JSONDecoder().decode(Text.self, from: Data(line.utf8)) {
        print(String(data: try JSONEncoder().encode(["en": t.text, "uk": (try? await session.translate(t.text).targetText) ?? ""]), encoding: .utf8)!)
        continue
    }
    guard let t = try? JSONDecoder().decode(Text.self, from: Data(line.utf8)) else { continue }
    let split = NLTokenizer(unit: .sentence); split.string = t.text
    for r in split.tokens(for: t.text.startIndex..<t.text.endIndex) {
        let s = String(t.text[r]).trimmingCharacters(in: .whitespacesAndNewlines)
        let tagger = NLTagger(tagSchemes: [.nameTypeOrLexicalClass, .lemma]); tagger.string = t.text
        tagger.setLanguage(.english, range: r)
        var words: [Word] = []
        tagger.enumerateTags(in: r, unit: .word, scheme: .nameTypeOrLexicalClass, options: [.omitWhitespace]) { tag, w in
            let lemma = tagger.tag(at: w.lowerBound, unit: .word, scheme: .lemma).0?.rawValue ?? t.text[w].lowercased()
            words.append(Word(at: w.lowerBound.utf16Offset(in: t.text), end: w.upperBound.utf16Offset(in: t.text), text: String(t.text[w]), tag: tag?.rawValue ?? "", lemma: lemma))
            return true
        }
        let a = ProcessInfo.processInfo.systemUptime
        let uk = tagsOnly ? "" : (try? await session.translate(s).targetText) ?? ""
        print(String(data: try JSONEncoder().encode(Sentence(id: t.id, text: s, uk: uk, ms: Int((ProcessInfo.processInfo.systemUptime - a) * 1000), words: words)), encoding: .utf8)!)
        fflush(stdout)
    }
}
