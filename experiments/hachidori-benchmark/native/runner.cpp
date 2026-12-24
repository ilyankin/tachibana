// SPDX-License-Identifier: GPL-3.0-or-later
//
// The hoshidicts side of this benchmark. Its Rust twin is crates/tachibana-cli/examples/hachidori_perf.rs: both read
// the same taps in the same order and print the same JSON. This side gets the scan window of each tap.

#include <chrono>
#include <fstream>
#include <iostream>
#include <set>
#include <sstream>
#include <stdexcept>
#include <string>
#include <utility>
#include <vector>

#include <glaze/glaze.hpp>

#include "hoshidicts/deinflector.hpp"
#include "hoshidicts/importer.hpp"
#include "hoshidicts/lookup.hpp"
#include "hoshidicts/query.hpp"

struct Answer {
  std::optional<std::string> term;
  std::optional<std::string> reading;
  size_t matched = 0;
  size_t words = 0;
  size_t articles = 0;
};

struct Report {
  double ready_ms = 0;
  std::vector<double> pass_wall_ms;
  std::vector<std::vector<double>> samples_us;
  std::vector<Answer> answers;
};

struct Hit {
  std::string matched, deinflected, expression, reading;
  std::vector<std::string> trace, glossaries;
};

struct Row {
  std::string id;
  double lookup_ms = 0;
  std::vector<Hit> hits;
};

struct ImportReport {
  double import_ms = 0;
  std::string title;
};

using Clock = std::chrono::steady_clock;

static double ms_since(Clock::time_point started) {
  return std::chrono::duration<double, std::milli>(Clock::now() - started).count();
}

static size_t code_points(const std::string& text) {
  size_t count = 0;
  for (const unsigned char byte : text) count += (byte & 0xC0) != 0x80;
  return count;
}

static std::vector<std::string> read_lines(const std::string& path) {
  std::ifstream file(path);
  if (!file) throw std::runtime_error("cannot read " + path);
  std::vector<std::string> lines;
  for (std::string line; std::getline(file, line);) lines.push_back(std::move(line));
  return lines;
}

int main(int argc, char** argv) {
  const std::vector<std::string> args(argv + 1, argv + argc);
  if (args.size() == 3 && args[0] == "import") {
    const auto started = Clock::now();
    const auto result = dictionary_importer::import(args[2], args[1]);
    if (!result.success) {
      std::cerr << result.error << '\n';
      return 1;
    }
    std::cout << glz::write_json(ImportReport{ms_since(started), result.title}).value() << '\n';
    return 0;
  }
  // The answers of each tap for quality.py. Input lines: id, a tab, the text from the tapped character on.
  if (args.size() == 8 && args[0] == "hits") {
    DictionaryQuery query;
    if (!query.add_term_dict(args[1])) throw std::runtime_error(query.last_error());
    LookupOptions options;
    if (args[2] != "-") {
      if (!query.add_freq_dict(args[2])) throw std::runtime_error(query.last_error());
      options.frequency_dictionary = args[3];
      options.frequency_order = LookupFrequencyOrder::Ascending;
    }
    Deinflector deinflector;
    Lookup lookup(query, deinflector);
    std::vector<Row> rows;
    for (const auto& line : read_lines(args[4])) {
      const auto tab = line.find('\t');
      auto& row = rows.emplace_back();
      row.id = line.substr(0, tab);
      for (const auto& found : lookup.lookup(line.substr(tab + 1), std::stoi(args[6]), std::stoul(args[7]), options)) {
        Hit hit{.matched = found.matched,
                .deinflected = found.deinflected,
                .expression = found.term.expression,
                .reading = found.term.reading};
        for (const auto& step : found.trace) hit.trace.push_back(step.name);
        for (const auto& glossary : found.term.glossaries) hit.glossaries.push_back(glossary.glossary);
        row.hits.push_back(std::move(hit));
      }
    }
    std::ofstream(args[5]) << glz::write_json(rows).value();
    return 0;
  }
  if (args.size() != 9 || args[0] != "run") {
    std::cerr << "usage: import <dir> <zip> | run <term_dir> <freq_dir|-> <freq_title|-> <queries> <schedule>"
                 " <text|no-text> <max_results> <scan_length>\n";
    return 2;
  }

  const auto queries = read_lines(args[4]);
  std::vector<std::vector<size_t>> schedule;
  for (const auto& line : read_lines(args[5])) {
    std::istringstream row(line);
    auto& order = schedule.emplace_back();
    for (size_t index; row >> index;) order.push_back(index);
  }
  const int max_results = std::stoi(args[7]);
  const size_t scan_length = std::stoul(args[8]);

  Report report;
  auto started = Clock::now();
  DictionaryQuery query;
  if (!query.add_term_dict(args[1])) throw std::runtime_error(query.last_error());
  LookupOptions options;
  options.glossary_text = args[6] == "text";
  if (args[2] != "-") {
    if (!query.add_freq_dict(args[2])) throw std::runtime_error(query.last_error());
    options.frequency_dictionary = args[3];
    options.frequency_order = LookupFrequencyOrder::Ascending;
  }
  Deinflector deinflector;
  Lookup lookup(query, deinflector);

  // One timed call. The vector is destroyed after the clock stops, as the Rust runner drops its result.
  const auto timed = [&](const std::string& text) {
    const auto begin = Clock::now();
    const auto results = lookup.lookup(text, max_results, scan_length, options);
    const double elapsed = ms_since(begin) * 1000;
    asm volatile("" : : "g"(results.data()) : "memory");
    return elapsed;
  };
  timed(queries.at(0));
  report.ready_ms = ms_since(started);

  // The first line of the schedule is the warm-up pass.
  for (size_t pass = 0; pass < schedule.size(); ++pass) {
    std::vector<double> row(queries.size());
    started = Clock::now();
    for (const size_t index : schedule[pass]) row[index] = timed(queries[index]);
    if (pass > 0) {
      report.pass_wall_ms.push_back(ms_since(started));
      report.samples_us.push_back(std::move(row));
    }
  }

  // What each query found, outside the timed passes.
  for (const auto& text : queries) {
    const auto results = lookup.lookup(text, max_results, scan_length, options);
    Answer answer;
    std::set<std::pair<std::string, std::string>> words;
    for (const auto& result : results) {
      words.emplace(result.term.expression, result.term.reading);
      answer.articles += result.term.glossaries.size();
    }
    answer.words = words.size();
    if (!results.empty()) {
      answer.term = results.front().term.expression;
      // Yomitan leaves the reading empty when it equals the term; tachibana reports the term.
      answer.reading = results.front().term.reading.empty() ? results.front().term.expression : results.front().term.reading;
      answer.matched = code_points(results.front().matched);
    }
    report.answers.push_back(std::move(answer));
  }
  std::cout << glz::write<glz::opts{.skip_null_members = false}>(report).value() << '\n';
}
