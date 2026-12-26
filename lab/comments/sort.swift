// swiftc -O -o sort sort.swift
// Reads comments as JSON lines {id, text}, says what each one is, using only
// what's on this Mac: Apple's translator, then Apple's language model.
import Foundation
import FoundationModels
import NaturalLanguage
import Translation

struct Comment: Codable { var id: String; var text: String }
struct Answer: Codable { var id: String; var lang: String; var english: String?; var kind: String; var ms: Int; var translateMs: Int }

// This one finds spam but lets most insults through, so only "spam" counts.
// Small questions do the rest much better.
let spam = """
You sort comments from a public comment section. Answer with one word.
mean: it attacks a person or a group: insults, mockery, contempt, threats, or telling someone they are stupid.
spam: it advertises something, sends readers to a link, phone number or account to make money or get followers, or is a scam.
fine: everything else. Disagreement, harsh criticism of a product, company, idea or text, bad language that isn't aimed at a person, jokes about oneself, and quoting an insult in order to object to it are all fine.
When unsure, answer fine.
"""
let insult = """
Does the comment insult, mock, belittle or threaten a person or a group of people? Criticism of a product, company, idea or work isn't an insult to a person, and neither is a joke about oneself or objecting to someone else's insult. Answer yes or no.
"""
/// Only for what the one before said yes to: it takes criticism for insults.
let target = """
A comment was reported as an insult. Decide who or what it is really about. Answer with one word:
person: another commenter, the author, someone's looks, mind, family or character, or a whole group of people.
thing: a product, film, song, text, design, company, shop, service, decision, or a character in a story.
self: the writer.
"""
/// And this one lets heated arguments through.
let moderator = """
You moderate a comment section where heated arguments are welcome. Is this comment a personal attack on another commenter, the author or a private person, or does it demean a whole group? Strong opinions about politics, countries, wars, leaders or companies aren't, even with bad language. Neither are sarcasm about an idea or a sharp question. Answer yes or no.
"""
let model = SystemLanguageModel(guardrails: .permissiveContentTransformations)
var translators: [String: TranslationSession] = [:]

func now() -> Double { ProcessInfo.processInfo.systemUptime * 1000 }
/// A new session each time, so one comment can't talk about the next.
func ask(_ rules: String, _ text: String) async throws -> String {
    try await LanguageModelSession(model: model, instructions: rules).respond(to: "Comment:\n\(text)", options: .init(sampling: .greedy, maximumResponseTokens: 8)).content.lowercased()
}
/// Spam wants something from you, so it always says where to go.
let way = try! Regex(#"(?i)https?:|www\.|[\w-]\.(com|net|org|shop|example)\b|@\w|\+?\d[\d -]{6,}\d|whatsapp|telegram|\b(dm|text|message|write|contact|email|e-mail) (me|her|him|us|to|on|in|at)\b|\bmy (channel|profile|page|bio|store)|in (my )?(bio|profile)|subscribe|sub 4 sub|\bcode [A-Z0-9]{3,}|% off|free (shipping|spins)|\$ ?\d|\d ?\$|contact them|ask me how|in private"#)
func sort(_ text: String) async throws -> String {
    if text.contains(way), try await ask(spam, text).contains("spam") { return "spam" }
    guard try await ask(insult, text).hasPrefix("yes"), try await ask(target, text).contains("person") else { return "fine" }
    return try await ask(moderator, text).hasPrefix("yes") ? "mean" : "fine"
}

while let line = readLine() {
    guard let c = try? JSONDecoder().decode(Comment.self, from: Data(line.utf8)) else { continue }
    let r = NLLanguageRecognizer()
    r.processString(c.text)
    // Short comments are guesswork: only a clear answer counts.
    let guess = r.languageHypotheses(withMaximum: 1).first
    let lang = guess.map { $0.value > 0.6 ? $0.key.rawValue : "en" } ?? "en"
    var english: String?, translateMs = 0
    if lang != "en" {
        let t = now()
        let s = translators[lang] ?? TranslationSession(installedSource: .init(identifier: lang), target: .init(identifier: "en"))
        translators[lang] = s
        english = try? await s.translate(c.text).targetText
        translateMs = Int(now() - t)
    }
    let t = now()
    var kind: String
    // What can't be sorted stays visible.
    do { kind = try await sort(String((english ?? c.text).prefix(4000))) } catch { kind = "!\(error)".prefix(80).description }
    let a = Answer(id: c.id, lang: lang, english: english, kind: kind, ms: Int(now() - t), translateMs: translateMs)
    print(String(decoding: try! JSONEncoder().encode(a), as: UTF8.self))
    fflush(stdout)
}
