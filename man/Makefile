# pandoc's output varies between versions, so we pin one: CI regenerates
# ffs.1 with this version and fails if the committed copy differs
PANDOC_VERSION = 3.11

.PHONY: clean pandoc-version

ffs.1: ../docs/ffs.1.md
	@pandoc --version | head -n 1 | grep -qx 'pandoc $(PANDOC_VERSION)' || \
	  { echo "error: need pandoc $(PANDOC_VERSION), have $$(pandoc --version | head -n 1)" >&2; exit 1; }
	pandoc --standalone --from markdown-smart --to man $< -o $@

pandoc-version:
	@echo $(PANDOC_VERSION)

clean:
	rm ffs.1
