# pandoc's output varies between versions, so we pin one: CI regenerates
# the manpages with this version and fails if the committed copies differ
PANDOC_VERSION = 3.11

MANPAGES = ffs.1 pack.1 unpack.1

.PHONY: all check-pandoc clean pandoc-version

all: $(MANPAGES)

%.1: ../docs/%.1.md | check-pandoc
	pandoc --standalone --from markdown-smart --to man $< -o $@

check-pandoc:
	@pandoc --version | head -n 1 | grep -qx 'pandoc $(PANDOC_VERSION)' || \
	  { echo "error: need pandoc $(PANDOC_VERSION), have $$(pandoc --version | head -n 1)" >&2; exit 1; }

pandoc-version:
	@echo $(PANDOC_VERSION)

clean:
	rm -f $(MANPAGES)
