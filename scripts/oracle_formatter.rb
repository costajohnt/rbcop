# Oracle output for rbcop's parity gate: emacs format plus each offense's range end
# (`path:line:col:last_line:last_col: S: [Correctable] Cop/Name: message`), which rbcop prints with
# `-f rbcop-oracle`. Messages with invalid UTF-8 (cops quoting string values such as "\xff") are
# scrubbed to U+FFFD instead of crashing the run.
# Used by scripts/oracle.sh: rubocop -r ./scripts/oracle_formatter.rb -f RuboCop::Formatter::RbcopOracleFormatter
# With $RBCOP_ORACLE_RUN set it also writes how far the run got to that file: `<files to inspect>
# <files reported>`, then the files begun but not reported, one per line. RuboCop calls `finished`
# when an exception ends the run too; a process that was killed leaves no file.
module RuboCop
  module Formatter
    class RbcopOracleFormatter < BaseFormatter
      def started(target_files)
        @targets = target_files.size
        @begun = {}
      end

      def file_started(file, _options)
        @begun[file] = true
      end

      def file_finished(file, offenses)
        @begun.delete(file)
        offenses.each do |o|
          output.printf(
            "%<path>s:%<line>d:%<column>d:%<last_line>d:%<last_column>d: %<severity>s: %<message>s\n",
            path: file,
            line: o.line,
            column: o.real_column,
            last_line: o.last_line,
            last_column: o.last_column,
            severity: o.severity.code,
            message: message(o)
          )
        end
      end

      def finished(inspected_files)
        path = ENV.fetch('RBCOP_ORACLE_RUN', nil)
        File.write(path, ["#{@targets} #{inspected_files.size}", *@begun.keys, ''].join("\n")) if path
      end

      private

      def message(offense)
        message = offense.correctable? ? "[Correctable] #{offense.message}" : offense.message
        message.scrub.tr("\n", ' ')
      end
    end
  end
end
