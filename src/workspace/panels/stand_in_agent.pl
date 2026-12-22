#!/usr/bin/perl
# A stand-in for the agent's `list-dirs` in the tests of `folders`. What it is
# asked goes in `asked` in the home folder, a line for each question: `all` or
# `one` (a folder by itself), and the folders as they were given. What it says
# is in a file `all` or `one` there. As long as there is a file `hold` it says
# nothing about one folder; and if the ssh it was asked over is ended in that
# time, it puts the line in `ended`.
use strict; use warnings;
my ($what, $given, $alone) = @ARGV;
if (($what // '') eq 'list-history') { print qq({"conversations":[]}\n); exit 0 }
exit 2 if ($what // '') ne 'list-dirs';
my $home = $ENV{HOME};
my $which = ($alone // '') eq 'inside' ? 'one' : 'all';
my $line = join(' ', $which, pack('H*', $given) =~ /"([^"]*)"/g) . "\n";
sub note { open my $file, '>>', "$home/$_[0]" or die; syswrite $file, $line }
my $asker = getppid;
note('asked');
while ($which eq 'one' && -e "$home/hold") {
    if (getppid != $asker) { note('ended'); exit 0 }
    select undef, undef, undef, 0.01;
}
open my $said, '<', "$home/$which" or die;
print <$said>, "\n";
